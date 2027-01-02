//! The standing queries the daemon keeps over every project's records, each opened once, before the
//! daemon listens, for every service that listens through it. The daemon does not start without those
//! that routing listens through.

use ankurah::error::RetrievalError;
use ankurah::LiveQuery;
use fwd_core::messages::MessageParts;
use fwd_core::model::*;
use fwd_core::project_graph::{NodeGraph, RecordViews};
use tracing::info;

/// The daemon's standing queries over every project's records, which its services listen through.
/// One exists only once the waits for its rows have ended, so no service can start before that. The
/// daemon listens later still, because a live query never learns of a record written between its first
/// read of the store and the moment it is registered for changes.
///
/// A service is handed `&StandingQueries`, calls `subscribe` on each query it wants, and keeps the
/// guard this gives, whose end is the end of its listening. It is given each change set as Ankurah
/// made it, with nothing left out. What its listener must know:
///
/// - It is called inside the commit of whoever wrote, which goes on once it returns: it takes what it
///   needs and returns at once.
/// - It hears a change to any component of a record, also of one the query does not name: a task's
///   new title comes to a listener on `tasks`.
/// - Views are live, and one may already show a later change than the one it came with.
/// - A record that comes to match a query in an update is added without having been made then.
/// - A record given as removed has not ended: Ankurah deletes none, and a node that is reset gives
///   every record as removed.
/// - A query's first rows may still come, as `initial`, to a listener that subscribed after the wait
///   for them, because Ankurah wakes whoever waits before it sends them. So a listener may be given
///   records that its service has read from the query already.
pub(crate) struct StandingQueries {
    pub(crate) messages: LiveQuery<(PlacementView, MessageParts)>,
    pub(crate) tasks: LiveQuery<TaskView>,
    pub(crate) relations: LiveQuery<RelationView>,
    pub(crate) decisions: LiveQuery<DecisionView>,
    pub(crate) principals: LiveQuery<PrincipalView>,
}

impl StandingQueries {
    /// The queries over every project's records in `node`. Fails where one that routing listens
    /// through does not open.
    pub(crate) async fn open(node: &NodeGraph) -> Result<StandingQueries, RetrievalError> {
        let queries = StandingQueries {
            messages: node.query_all()?,
            tasks: node.query_all()?,
            relations: node.query_all()?,
            decisions: node.query_all()?,
            principals: node.query_all()?,
        };
        // Side by side, so that the log has each at its own time.
        tokio::try_join!(
            holds_its_rows("messages", &queries.messages),
            holds_its_rows("tasks", &queries.tasks),
            holds_its_rows("relations", &queries.relations),
            holds_its_rows("decisions", &queries.decisions),
            holds_its_rows("principals", &queries.principals),
        )?;
        Ok(queries)
    }
}

/// Waits for the rows of `query`, which gives the `records`, and has the log say that it has them, and how many.
async fn holds_its_rows<R: RecordViews>(records: &'static str, query: &LiveQuery<R>) -> Result<(), RetrievalError> {
    query.wait_initialized().await?;
    info!("the standing query of {records} holds its rows, {} of them", query.resultset().len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ankurah::changes::ChangeSet;
    use ankurah::policy::DEFAULT_CONTEXT;
    use ankurah::signals::{Subscribe, SubscriptionGuard};
    use ankurah::EntityId;
    use ankurah_commons::records::Title;
    use ankurah_storage_sqlite::SqliteStorageEngine;
    use anyhow::{bail, Result};
    use fwd_core::ops::{self, CreateDecision, CreateTask, MessageContext};
    use fwd_core::project_graph::ProjectGraph;
    use fwd_core::{durable, intentions};
    use std::collections::BTreeMap;
    use std::time::Duration;
    use tokio::sync::mpsc;
    use tokio::time::timeout;

    /// How long a test waits for what must come: it only detects what never does.
    const MINUTE: Duration = Duration::from_secs(60);

    /// A project alone in a store in memory: the node's records, and the project's graph.
    async fn project() -> Result<(NodeGraph, ProjectGraph)> {
        let node = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
        let ctx = node.context_async(DEFAULT_CONTEXT).await?;
        Ok((NodeGraph::new(ctx.clone()), ProjectGraph::ensure(ctx, uuid::Uuid::new_v4(), "relay").await?))
    }

    /// The id of each task a listener on `tasks` is told of as updated, as it is told, for as long as
    /// the guard is held.
    fn updated(tasks: &LiveQuery<TaskView>) -> (mpsc::UnboundedReceiver<EntityId>, SubscriptionGuard) {
        let (tx, heard) = mpsc::unbounded_channel();
        let guard = tasks.subscribe(move |changes: ChangeSet<TaskView>| {
            for task in changes.updated() {
                let _ = tx.send(task.id());
            }
        });
        (heard, guard)
    }

    /// Returns once `heard` has given `task`, whatever it gives before.
    async fn told_of(heard: &mut mpsc::UnboundedReceiver<EntityId>, task: EntityId) -> Result<()> {
        timeout(MINUTE, async {
            while let Some(id) = heard.recv().await {
                if id == task {
                    return Ok(());
                }
            }
            bail!("the listener has gone");
        })
        .await?
    }

    /// A task's title is changed by a transaction that writes nothing else, so that no component the
    /// query of tasks names changes. Two services' listeners on that one query are each told of the
    /// task, as updated.
    #[tokio::test]
    async fn a_change_of_a_tasks_title_alone_comes_to_every_listener_on_the_query_of_tasks() -> Result<()> {
        let (node, graph) = project().await?;
        let ines = ops::ensure_principal(&graph, "ines", "Ines", PrincipalKind::Human, None).await?;
        let spec = CreateTask { title: "Cap the backoff".into(), ..Default::default() };
        let task = ops::create_task(&graph, ines, spec).await?;
        let queries = StandingQueries::open(&node).await?;
        let (mut first, _first_listens) = updated(&queries.tasks);
        let (mut second, _second_listens) = updated(&queries.tasks);

        let view: TaskView = graph.get(task).await?;
        let trx = graph.begin();
        trx.edit_part::<Title>(&view).await?.title()?.set(&"Cap the backoff at 30s".to_string())?;
        trx.commit().await?;

        told_of(&mut first, task).await?;
        told_of(&mut second, task).await?;
        Ok(())
    }

    /// The ids of records, in order, by the kind of record they are of.
    type ByKind = BTreeMap<&'static str, Vec<EntityId>>;

    /// A project that holds one record or more of each kind a standing query is of, all made by fwd's
    /// own operations: the node's records, and those that each query is to hold.
    async fn one_of_each() -> Result<(NodeGraph, ByKind)> {
        let (node, graph) = project().await?;
        let ines = ops::ensure_principal(&graph, "ines", "Ines", PrincipalKind::Human, None).await?;
        let implementer = Some(AgentRole::Implementer);
        let tide = ops::add_principal(&graph, "impl-tide", implementer, None, None, None, None).await?;
        let spec = CreateTask { title: "Cap the backoff".into(), ..Default::default() };
        let task = ops::create_task(&graph, ines, spec).await?;
        let about_nothing = MessageContext::default();
        let message = ops::post_message(&graph, ines, "Name the page.", MessagePriority::Next, about_nothing).await?;
        let ruling = "Three attempts, then the error is shown.".to_string();
        let spec = CreateDecision { title: "Retries end".into(), decision: ruling, ..Default::default() };
        let decision = ops::create_decision(&graph, ines, spec).await?;
        let words = "The list stays.".to_string();
        let intention = intentions::create(&graph, tide, "Readers keep their place", words, None).await?;
        let assigned = intentions::assign(&graph, tide, &intention, tide).await?.id();

        let relations = graph.all::<RelationView>().await?;
        assert!(relations.iter().any(|r| r.id() == assigned), "the assignment is a relation");
        let mut made = ByKind::from([
            ("messages", vec![message]),
            ("tasks", vec![task]),
            ("relations", relations.iter().map(|r| r.id()).collect()),
            ("decisions", vec![decision]),
            ("principals", vec![ines, tide]),
        ]);
        made.values_mut().for_each(|ids| ids.sort());
        Ok((node, made))
    }

    /// What each query holds.
    fn held(queries: &StandingQueries) -> ByKind {
        ByKind::from([
            ("messages", queries.messages.ids_sorted()),
            ("tasks", queries.tasks.ids_sorted()),
            ("relations", queries.relations.ids_sorted()),
            ("decisions", queries.decisions.ids_sorted()),
            ("principals", queries.principals.ids_sorted()),
        ])
    }

    /// The daemon's own way to open them, over a store that holds records of each kind: every query
    /// holds the records of its kind when the owner is given out.
    #[tokio::test]
    async fn in_an_ordinary_start_every_query_holds_its_rows_when_the_owner_is_given_out() -> Result<()> {
        let (node, made) = one_of_each().await?;
        let queries = StandingQueries::open(&node).await?;
        assert_eq!(held(&queries), made);
        Ok(())
    }
}
