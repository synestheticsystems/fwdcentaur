//! The standing queries the daemon keeps over every project's records, each opened once, before the
//! daemon listens, for every service that listens through it. The daemon does not start without those
//! that routing listens through. The two that are there for the search index alone have a
//! bound, and the daemon starts whether or not they hold their rows by then.

use ankurah::error::RetrievalError;
use ankurah::LiveQuery;
use ankurah_commons::cognition::IntentionView;
use fwd_core::messages::MessageParts;
use fwd_core::model::*;
use fwd_core::project_graph::{NodeGraph, RecordViews};
use std::future::Future;
use std::time::Duration;
use tracing::info;

/// How long the daemon's start waits for the rows of the queries it can start without, from when the
/// others hold theirs. A command gives a daemon it started ten seconds to answer (`START_DEADLINE` in
/// `fwd_core::daemon`), and the store, the other queries and every project open in them too, so this
/// may take only a small part of the ten. Every scope and intention of a large store is read in much
/// less.
const LONGEST_WAIT: Duration = Duration::from_secs(2);

/// The daemon's standing queries over every project's records, which its services listen through.
/// One exists only once the waits for its rows have ended, so no service can start before that. The
/// daemon listens later still, because a live query never learns of a record written between its first
/// read of the store and the moment it is registered for changes.
///
/// Routing listens through the first five, which hold their rows in every daemon that runs. Of the
/// other two each may be [`OptionalQuery::Unready`].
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
    // TODO: hold `scopes` and `intentions` no longer, once `changed_since_it_was_level` (`services/search/reading.rs`)
    // answers with a list by Ankurah's digest tree. They are open for the search index alone, which has every record of
    // theirs at hand so. It could ask for that list again as the daemon runs, and read by its id each record named. The
    // other five stay, since routing listens through them.
    pub(crate) scopes: OptionalQuery<ScopeView>,
    /// By the component that makes a record an intention: by placement and title alone it would hold
    /// memories too, and a query that named the title would pass over an intention without one.
    pub(crate) intentions: OptionalQuery<(PlacementView, IntentionView)>,
}

impl StandingQueries {
    /// The queries over every project's records in `node`. Fails where one that routing listens
    /// through does not open.
    pub(crate) async fn open(node: &NodeGraph) -> Result<StandingQueries, RetrievalError> {
        let asked = Asked::of(node)?;
        let (scopes, intentions) = (rows_of(&asked.scopes), rows_of(&asked.intentions));
        asked.settled(scopes, intentions, LONGEST_WAIT).await
    }

    /// The queries that did not hold their rows when the services started, each by the records it is
    /// of, and why. It stays so for as long as the daemon runs ([`OptionalQuery::Unready`]), also once
    /// search has read one of them again.
    pub(crate) fn unready(&self) -> Vec<(&'static str, &WhyUnready)> {
        [("scopes", self.scopes.why_unready()), ("intentions", self.intentions.why_unready())]
            .into_iter()
            .filter_map(|(records, why)| Some((records, why?)))
            .collect()
    }
}

/// A standing query the daemon can start without, as it stood when the wait for its rows ended.
pub(crate) enum OptionalQuery<R: RecordViews> {
    /// It held its rows before any service started, and so before the daemon listened.
    Ready(LiveQuery<R>),
    /// It did not. Its rows may come later, and it then looks whole and is not: what was written while
    /// it opened is missing from it until its selection is read again ([`NodeGraph::read_again`]). So
    /// this says what happened at the start, and is never worked out anew from the query.
    Unready {
        /// None where the node refused to open it at all.
        query: Option<LiveQuery<R>>,
        why: WhyUnready,
    },
}

/// Why a standing query did not hold its rows when the services started.
#[derive(Debug, thiserror::Error)]
pub(crate) enum WhyUnready {
    #[error("it could not be opened: {0}")]
    Failed(RetrievalError),
    /// With how long the start waited.
    #[error("its rows did not come within {0:?}")]
    Late(Duration),
}

impl<R: RecordViews> OptionalQuery<R> {
    /// `asked`, the query of `records`, once the wait for its rows, `rows`, has ended, or `longest` has passed.
    async fn settled(
        records: &'static str,
        asked: AskedFor<R>,
        rows: impl Future<Output = Rows>,
        longest: Duration,
    ) -> OptionalQuery<R> {
        let query = match asked {
            Ok(query) => query,
            Err(refused) => return OptionalQuery::Unready { query: None, why: WhyUnready::Failed(refused) },
        };
        let why = match tokio::time::timeout(longest, rows).await {
            Ok(Ok(())) => {
                say_what_it_holds(records, &query);
                return OptionalQuery::Ready(query);
            }
            Ok(Err(failed)) => WhyUnready::Failed(failed),
            Err(_) => WhyUnready::Late(longest),
        };
        OptionalQuery::Unready { query: Some(query), why }
    }

    /// The query, ready or not. One that is not ready tells of changes all the same, and holds what has come to it.
    pub(crate) fn query(&self) -> Option<&LiveQuery<R>> {
        match self {
            OptionalQuery::Ready(query) => Some(query),
            OptionalQuery::Unready { query, .. } => query.as_ref(),
        }
    }

    pub(crate) fn why_unready(&self) -> Option<&WhyUnready> {
        match self {
            OptionalQuery::Ready(_) => None,
            OptionalQuery::Unready { why, .. } => Some(why),
        }
    }
}

/// The standing queries as the node answered when it was asked for them, before any is known to hold
/// its rows.
pub(crate) struct Asked {
    messages: LiveQuery<(PlacementView, MessageParts)>,
    tasks: LiveQuery<TaskView>,
    relations: LiveQuery<RelationView>,
    decisions: LiveQuery<DecisionView>,
    principals: LiveQuery<PrincipalView>,
    pub(crate) scopes: AskedFor<ScopeView>,
    pub(crate) intentions: AskedFor<(PlacementView, IntentionView)>,
}

/// An [`OptionalQuery`] as the node answered: the query, or why the node refused to open it.
type AskedFor<R> = Result<LiveQuery<R>, RetrievalError>;

/// How a wait for a query's rows ends: with the rows held, or with why they never will be.
type Rows = Result<(), RetrievalError>;

/// The wait for the rows of `asked`.
pub(crate) fn rows_of<R: RecordViews>(asked: &AskedFor<R>) -> impl Future<Output = Rows> {
    let asked = asked.clone();
    async move { asked?.wait_initialized().await }
}

/// Waits for the rows of `query`, which gives the `records`.
async fn holds_its_rows<R: RecordViews>(records: &'static str, query: &LiveQuery<R>) -> Rows {
    query.wait_initialized().await?;
    say_what_it_holds(records, query);
    Ok(())
}

/// Has the log say that `query`, which gives the `records`, has its rows now, and how many.
fn say_what_it_holds<R: RecordViews>(records: &'static str, query: &LiveQuery<R>) {
    info!("the standing query of {records} holds its rows, {} of them", query.resultset().len());
}

impl Asked {
    /// Asks `node` for all of them, so that they read the store side by side, those that routing
    /// listens through first.
    pub(crate) fn of(node: &NodeGraph) -> Result<Asked, RetrievalError> {
        Ok(Asked {
            messages: node.query_all()?,
            tasks: node.query_all()?,
            relations: node.query_all()?,
            decisions: node.query_all()?,
            principals: node.query_all()?,
            scopes: node.query_all(),
            intentions: node.query_all(),
        })
    }

    /// The queries once the waits for their rows have ended: first routing's, which have no bound and
    /// of which each must open, and then, side by side, `scopes` and `intentions`, the waits for the rows
    /// of the other two ([`rows_of`]), each for `longest` at most. That time begins only once routing's
    /// hold their rows, so that a large store does not use it up before.
    pub(crate) async fn settled(
        self,
        scopes: impl Future<Output = Rows>,
        intentions: impl Future<Output = Rows>,
        longest: Duration,
    ) -> Result<StandingQueries, RetrievalError> {
        // Side by side, so that the log has each at its own time.
        tokio::try_join!(
            holds_its_rows("messages", &self.messages),
            holds_its_rows("tasks", &self.tasks),
            holds_its_rows("relations", &self.relations),
            holds_its_rows("decisions", &self.decisions),
            holds_its_rows("principals", &self.principals),
        )?;
        let (scopes, intentions) = tokio::join!(
            OptionalQuery::settled("scopes", self.scopes, scopes, longest),
            OptionalQuery::settled("intentions", self.intentions, intentions, longest),
        );
        Ok(StandingQueries {
            messages: self.messages,
            tasks: self.tasks,
            relations: self.relations,
            decisions: self.decisions,
            principals: self.principals,
            scopes,
            intentions,
        })
    }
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
    use fwd_core::memories::{self, Actor, NewMemory};
    use fwd_core::ops::{self, CreateDecision, CreateScope, CreateTask, MessageContext};
    use fwd_core::project_graph::ProjectGraph;
    use fwd_core::working_set::Holder;
    use fwd_core::{durable, intentions};
    use std::collections::BTreeMap;
    use std::future::{pending, ready};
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
    /// own operations: the node's records, and those that each query is to hold. A memory, which has a
    /// placement and a title as an intention has, stands beside the one intention.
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
        let spec = CreateScope { title: "Reading".into(), ..Default::default() };
        let scope = ops::create_scope(&graph, ines, spec).await?;
        let words = "The list stays.".to_string();
        let intention = intentions::create(&graph, tide, "Readers keep their place", words, None).await?;
        let assigned = intentions::assign(&graph, tide, &intention, tide).await?.id();
        let actor = Actor::read(&graph, tide, Holder::Principal(tide)).await?;
        let why = "a second write made two records";
        let new = NewMemory { title: "The client retries reads alone", why, description: "" };
        let memory = memories::create(&graph, &actor, new).await?.memory.0.id();

        // The memory's attachment is a relation too, beside the intention's assignment.
        let relations = graph.all::<RelationView>().await?;
        assert!(relations.iter().any(|r| r.id() == assigned), "the assignment is a relation");
        assert!(relations.iter().any(|r| r.from_id().ok() == Some(memory)), "so is the memory's attachment");
        let mut made = ByKind::from([
            ("messages", vec![message]),
            ("tasks", vec![task]),
            ("relations", relations.iter().map(|r| r.id()).collect()),
            ("decisions", vec![decision]),
            ("principals", vec![ines, tide]),
            ("scopes", vec![scope]),
            ("intentions", vec![intention.0.id()]),
        ]);
        made.values_mut().for_each(|ids| ids.sort());
        Ok((node, made))
    }

    /// What each query holds; nothing is said of one that is not ready.
    fn held(queries: &StandingQueries) -> ByKind {
        let mut held = ByKind::from([
            ("messages", queries.messages.ids_sorted()),
            ("tasks", queries.tasks.ids_sorted()),
            ("relations", queries.relations.ids_sorted()),
            ("decisions", queries.decisions.ids_sorted()),
            ("principals", queries.principals.ids_sorted()),
        ]);
        if let OptionalQuery::Ready(scopes) = &queries.scopes {
            held.insert("scopes", scopes.ids_sorted());
        }
        if let OptionalQuery::Ready(intentions) = &queries.intentions {
            held.insert("intentions", intentions.ids_sorted());
        }
        held
    }

    /// `made` without the records of `kind`.
    fn without(kind: &str, mut made: ByKind) -> ByKind {
        made.remove(kind).expect("a kind of record a query is of");
        made
    }

    /// The daemon's own way to open them, over a store that holds records of each kind: every query
    /// holds the records of its kind when the owner is given out, the one of intentions the intention and
    /// not the memory beside it, and none is told of as not ready.
    #[tokio::test]
    async fn in_an_ordinary_start_every_query_holds_its_rows_when_the_owner_is_given_out() -> Result<()> {
        let (node, made) = one_of_each().await?;
        let queries = StandingQueries::open(&node).await?;
        assert_eq!(held(&queries), made);
        assert!(queries.unready().is_empty(), "{:?}", queries.unready());
        Ok(())
    }

    /// The wait for the scopes' rows ends in an error, as it does where a scope's stored state cannot be
    /// read: the owner is given out all the same, names the scopes and the error, keeps the query, and
    /// the other six hold their rows.
    #[tokio::test]
    async fn a_query_of_the_two_whose_rows_cannot_be_read_is_named_and_the_others_hold_theirs() -> Result<()> {
        let (node, made) = one_of_each().await?;
        let asked = Asked::of(&node)?;
        let damaged = ready(Err(RetrievalError::Other("a scope's state is damaged".into())));
        let intentions = rows_of(&asked.intentions);
        let queries = asked.settled(damaged, intentions, MINUTE).await?;
        let unready = queries.unready();
        let [("scopes", why @ WhyUnready::Failed(_))] = unready[..] else { panic!("{unready:?}") };
        assert!(why.to_string().contains("a scope's state is damaged"), "{why}");
        assert!(matches!(queries.scopes, OptionalQuery::Unready { query: Some(_), .. }), "the query is kept");
        assert_eq!(held(&queries), without("scopes", made));
        Ok(())
    }

    /// The node refuses to open the query of intentions and gives none: the owner is given out all the
    /// same, names the intentions and the refusal, and the other six hold their rows.
    #[tokio::test]
    async fn a_query_of_the_two_that_the_node_refuses_is_named_and_the_others_hold_their_rows() -> Result<()> {
        let (node, made) = one_of_each().await?;
        let refused = Err(RetrievalError::Other("no intention is defined here".into()));
        let asked = Asked { intentions: refused, ..Asked::of(&node)? };
        let (scopes, intentions) = (rows_of(&asked.scopes), rows_of(&asked.intentions));
        let queries = asked.settled(scopes, intentions, MINUTE).await?;
        let unready = queries.unready();
        let [("intentions", why @ WhyUnready::Failed(_))] = unready[..] else { panic!("{unready:?}") };
        assert!(why.to_string().contains("no intention is defined here"), "{why}");
        assert!(matches!(queries.intentions, OptionalQuery::Unready { query: None, .. }), "there is no query");
        assert_eq!(held(&queries), without("intentions", made));
        Ok(())
    }

    /// The owner over `node` whose query of scopes had not come by its rows when `longest` had passed.
    async fn with_late_scopes(node: &NodeGraph, longest: Duration) -> Result<StandingQueries> {
        let asked = Asked::of(node)?;
        // Held before the time begins, so that a loaded machine makes no other query late.
        rows_of(&asked.intentions).await?;
        let intentions = rows_of(&asked.intentions);
        // The minute only detects an owner that is never given out.
        Ok(timeout(MINUTE, asked.settled(pending(), intentions, longest)).await??)
    }

    /// The query of scopes never holds its rows: the owner is given out once the longest wait has passed,
    /// says of the scopes that they were late, and by how long a wait, and the other six hold their rows.
    #[tokio::test]
    async fn a_query_of_the_two_that_never_holds_its_rows_keeps_the_owner_back_no_longer_than_the_wait() -> Result<()> {
        let (node, made) = one_of_each().await?;
        let longest = Duration::from_millis(50);
        let queries = with_late_scopes(&node, longest).await?;
        let unready = queries.unready();
        assert!(matches!(unready[..], [("scopes", WhyUnready::Late(waited))] if *waited == longest), "{unready:?}");
        assert_eq!(held(&queries), without("scopes", made));
        Ok(())
    }

    /// The query of scopes comes by its rows after the start gave up on them, and then looks like any
    /// other: it is told of as late all the same, since what was written while it opened may be missing.
    #[tokio::test]
    async fn a_query_that_comes_by_its_rows_after_the_longest_wait_is_still_late() -> Result<()> {
        let (node, made) = one_of_each().await?;
        let queries = with_late_scopes(&node, Duration::from_millis(50)).await?;
        let OptionalQuery::Unready { query: Some(late), .. } = &queries.scopes else { panic!("the scopes are late") };
        timeout(MINUTE, late.wait_initialized()).await??;
        assert!(late.loaded());
        assert_eq!(late.ids_sorted(), made["scopes"]);
        let unready = queries.unready();
        assert!(matches!(unready[..], [("scopes", WhyUnready::Late(_))]), "{unready:?}");
        Ok(())
    }
}
