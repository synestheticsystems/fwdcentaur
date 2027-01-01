//! Services the daemon runs as live-query reactors, one of each for the daemon's node whatever the
//! number of projects it hosts (docs/DECISIONS.md, D177), over every project's records
//! (`fwd_core::project_graph::NodeGraph`). For now: routing, which turns new messages, tasks, status
//! changes, new assignees, relations, decisions, decision moves and a change of what a triage agent
//! serves into notifications (docs/design/agents-and-inbox.md), each change by the rules of the
//! project the record that changed is in, each notification in its recipient's project
//! (`fwd_core::routing`). Its standing queries name no project, so a record whose project changes
//! is an update the service already knows, which tells no one by itself, and its caches, keyed by
//! the record's id, stay right. Views are live, so the caches of statuses, assignees and what each
//! triage agent serves store values, and what a change set travels with its event, read when the
//! change arrived. A fresh entity is reported by the change set as both `added` and
//! `appeared`, so only `added` is consumed, and of it only what the change made ([`made`]); a
//! bounded set of handled ids guards against duplicates. What one author does on one task grows
//! the notification its recipient already holds unread (rule 10), which routing finds in the graph
//! each time rather than in a cache: a step and its comment join the same one whichever arrives
//! first, after a restart as before it, and an item routed twice is held once (`routing::apply`).

use ankurah::changes::{ChangeSet, ItemChange};
use ankurah::component::Views;
use ankurah::signals::Subscribe;
use ankurah::{EntityId, LiveQuery};
use anyhow::{anyhow, Result};
use fwd_core::messages::MessageParts;
use fwd_core::model::*;
use fwd_core::project_graph::{NodeGraph, ProjectGraph};
use fwd_core::{ops, routing};
use serde_json::Value;
use std::collections::HashMap;
use tokio::sync::mpsc;
use tracing::{info, warn};

/// What the subscriptions hand the worker. A task's or a decision's status, and a task's assignee,
/// are read in the subscription's callback, when the change arrives, and travel with the event
/// (`None` when they could not be read): the views are live, so by the time the worker reaches an
/// event its view may already show a later change. Read then, a creation and a move made right
/// after it would show the same status twice, and no one would be told of the move.
enum Event {
    Message((PlacementView, MessageParts)),
    TaskAdded(TaskView, Option<TaskStatus>, Assigned),
    TaskUpdated(TaskView, Option<TaskStatus>, Assigned),
    Relation(RelationView),
    DecisionAdded(DecisionView, Option<DecisionStatus>),
    DecisionUpdated(DecisionView, Option<DecisionStatus>),
    /// A principal made or changed, with what it served as a triage agent as the change arrived:
    /// none while it holds no triage or is retired (`ops::triage_standing`).
    Principal(PrincipalView, Option<ops::Serving>),
}

impl Event {
    /// The graph of the project the record that changed is in now, whose rules route the change.
    fn graph(&self, node: &NodeGraph) -> Result<ProjectGraph> {
        Ok(match self {
            Event::Message((placement, _)) => node.graph_of(placement),
            Event::TaskAdded(t, ..) | Event::TaskUpdated(t, ..) => node.graph_of(t),
            Event::Relation(r) => node.graph_of(r),
            Event::DecisionAdded(d, _) | Event::DecisionUpdated(d, _) => node.graph_of(d),
            Event::Principal(p, _) => node.graph_of(p),
        }?)
    }
}

/// A task's assignee as a change carried it: the assignee (`None` when it could not be read), and
/// who set it, as the task's context records (`ops::ASSIGNED_BY_KEY`).
#[derive(Debug, Clone, Default)]
struct Assigned {
    assignee: Option<Option<EntityId>>,
    by: Option<String>,
}

impl Assigned {
    fn of(t: &TaskView) -> Assigned {
        let context: Option<Value> = t.context().ok().map(Into::into);
        Assigned {
            assignee: ops::assignee_of(t).ok(),
            by: context.as_ref().and_then(|c| c.get(ops::ASSIGNED_BY_KEY)).and_then(Value::as_str).map(str::to_string),
        }
    }
}

/// Keeps the subscriptions and the worker alive; drop to stop routing.
pub struct Routing {
    _messages: LiveQuery<(PlacementView, MessageParts)>,
    _tasks: LiveQuery<TaskView>,
    _relations: LiveQuery<RelationView>,
    _decisions: LiveQuery<DecisionView>,
    _principals: LiveQuery<PrincipalView>,
    _guards: Vec<ankurah::signals::SubscriptionGuard>,
    _worker: tokio::task::JoinHandle<()>,
}

/// Starts routing for every project in the node `node` reads: what a record of any project causes
/// reaches whoever its project's rules name, in whichever project each is.
pub async fn start(node: NodeGraph) -> Result<Routing> {
    let (tx, rx) = mpsc::unbounded_channel::<Event>();

    let statuses = Statuses::seed(&node).await?;

    let messages = node.query_all::<(PlacementView, MessageParts)>()?;
    let tasks = node.query_all::<TaskView>()?;
    let relations = node.query_all::<RelationView>()?;
    let decisions = node.query_all::<DecisionView>()?;
    let principals = node.query_all::<PrincipalView>()?;
    messages.wait_initialized().await?;
    tasks.wait_initialized().await?;
    relations.wait_initialized().await?;
    decisions.wait_initialized().await?;
    principals.wait_initialized().await?;

    let mut guards = Vec::new();
    {
        let tx = tx.clone();
        guards.push(messages.subscribe(move |cs: ChangeSet<(PlacementView, MessageParts)>| {
            tracing::debug!(
                initial = cs.initial().len(),
                added = cs.added().len(),
                appeared = cs.appeared().len(),
                updated = cs.updated().len(),
                "message changeset"
            );
            for m in made(&cs) {
                let _ = tx.send(Event::Message(m));
            }
        }));
    }
    {
        let tx = tx.clone();
        guards.push(tasks.subscribe(move |cs: ChangeSet<TaskView>| {
            tracing::debug!(
                initial = cs.initial().len(),
                added = cs.added().len(),
                appeared = cs.appeared().len(),
                updated = cs.updated().len(),
                "task changeset"
            );
            for t in made(&cs) {
                let (status, assigned) = (t.status().ok(), Assigned::of(&t));
                let _ = tx.send(Event::TaskAdded(t, status, assigned));
            }
            for t in cs.updated() {
                let (status, assigned) = (t.status().ok(), Assigned::of(&t));
                let _ = tx.send(Event::TaskUpdated(t, status, assigned));
            }
        }));
    }
    {
        let tx = tx.clone();
        guards.push(relations.subscribe(move |cs: ChangeSet<RelationView>| {
            for r in made(&cs) {
                let _ = tx.send(Event::Relation(r));
            }
        }));
    }
    {
        let tx = tx.clone();
        guards.push(decisions.subscribe(move |cs: ChangeSet<DecisionView>| {
            for d in made(&cs) {
                let status = d.status().ok();
                let _ = tx.send(Event::DecisionAdded(d, status));
            }
            for d in cs.updated() {
                let status = d.status().ok();
                let _ = tx.send(Event::DecisionUpdated(d, status));
            }
        }));
    }
    {
        let tx = tx.clone();
        guards.push(principals.subscribe(move |cs: ChangeSet<PrincipalView>| {
            for p in cs.added().into_iter().chain(cs.updated()) {
                let standing = ops::triage_standing(&p);
                let _ = tx.send(Event::Principal(p, standing));
            }
        }));
    }

    let worker = tokio::spawn(worker(node, rx, statuses));
    info!("routing service started");
    Ok(Routing {
        _messages: messages,
        _tasks: tasks,
        _relations: relations,
        _decisions: decisions,
        _principals: principals,
        _guards: guards,
        _worker: worker,
    })
}

/// The records `cs` adds to a standing query that its change made, which routing tells of. A record
/// that comes to match a query in an update is added too: one does when an update gives it the
/// components a query reads, and telling of it would tell everyone of a record made long since. A
/// record made carries its creation in the events that add it.
fn made<R: Views + Clone>(cs: &ChangeSet<R>) -> Vec<R> {
    cs.changes
        .iter()
        .filter_map(|change| match change {
            ItemChange::Add { item, events } if events.iter().any(|e| e.payload.is_entity_create()) => {
                Some(item.clone())
            }
            _ => None,
        })
        .collect()
}

/// The last status routing saw for each task and decision, the last assignee for each task, and
/// what each principal served as a triage agent, so a change is told from a repeat. Views are
/// live, so values are stored.
#[derive(Default)]
struct Statuses {
    tasks: HashMap<EntityId, TaskStatus>,
    decisions: HashMap<EntityId, DecisionStatus>,
    assignees: HashMap<EntityId, Option<EntityId>>,
    triage: HashMap<EntityId, Option<ops::Serving>>,
}

impl Statuses {
    /// What routing remembers at its start, read from every project, so that the first change of an
    /// existing task, decision or principal has a "previous", and what exists then produces
    /// nothing: the assignments, and what each triage agent serves, whose waiting questions reach
    /// it as it takes a scope or the whole project, never at a start.
    async fn seed(node: &NodeGraph) -> Result<Statuses> {
        let mut statuses = Statuses::default();
        for t in node.all::<TaskView>().await? {
            if let Ok(s) = t.status() {
                statuses.tasks.insert(t.id(), s);
            }
            if let Ok(a) = ops::assignee_of(&t) {
                statuses.assignees.insert(t.id(), a);
            }
        }
        for d in node.all::<DecisionView>().await? {
            if let Ok(s) = d.status() {
                statuses.decisions.insert(d.id(), s);
            }
        }
        for p in node.all::<PrincipalView>().await? {
            statuses.triage.insert(p.id(), ops::triage_standing(&p));
        }
        Ok(statuses)
    }
}

async fn worker(node: NodeGraph, mut rx: mpsc::UnboundedReceiver<Event>, mut statuses: Statuses) {
    let mut handled: std::collections::VecDeque<EntityId> = std::collections::VecDeque::new();
    while let Some(event) = rx.recv().await {
        // Creation events are routed once per entity, whatever the change set reports.
        let key = match &event {
            Event::Message((placement, _)) => Some(placement.id()),
            Event::TaskAdded(t, ..) => Some(t.id()),
            Event::Relation(r) => Some(r.id()),
            Event::DecisionAdded(d, _) => Some(d.id()),
            Event::TaskUpdated(..) | Event::DecisionUpdated(..) | Event::Principal(..) => None,
        };
        if let Some(id) = key {
            if handled.contains(&id) {
                continue;
            }
            handled.push_back(id);
            if handled.len() > 4096 {
                handled.pop_front();
            }
        }
        if let Err(e) = handle(&node, event, &mut statuses).await {
            warn!(error = %format_args!("{e:#}"), "routing failed for an event");
        }
    }
}

/// The status an event carries, or why there is none.
fn carried<S>(status: Option<S>) -> Result<S> {
    status.ok_or_else(|| anyhow!("its status could not be read when the change arrived"))
}

/// The notification a task's change owes its assignee (rule 7): TaskAssigned when the assignee
/// the change carried differs from the last one routing saw for the task (none for a task it has
/// not seen), and never to whoever made the change. While the view already shows a later
/// assignee the change is left to the event that carries that one, as for statuses.
async fn assignment(
    graph: &ProjectGraph,
    statuses: &mut Statuses,
    t: &TaskView,
    carried: Assigned,
) -> Result<Vec<routing::Planned>> {
    let Some(current) = carried.assignee else { return Ok(vec![]) };
    let previous = statuses.assignees.insert(t.id(), current).flatten();
    if previous == current || ops::assignee_of(t).ok() != Some(current) {
        return Ok(vec![]);
    }
    let actor = carried.by.and_then(|s| s.parse::<EntityId>().ok());
    routing::plan_for_assignee(graph, t, previous, actor).await
}

async fn handle(node: &NodeGraph, event: Event, statuses: &mut Statuses) -> Result<()> {
    let graph = &event.graph(node)?;
    tracing::debug!(
        event = match &event {
            Event::Message(_) => "message",
            Event::TaskAdded(..) => "task_added",
            Event::TaskUpdated(..) => "task_updated",
            Event::Relation(_) => "relation",
            Event::DecisionAdded(..) => "decision_added",
            Event::DecisionUpdated(..) => "decision_updated",
            Event::Principal(..) => "principal",
        },
        "routing event"
    );
    // A status change is routed from the previous status the cache holds to the one the event
    // carries. The plans read the view, though, so while the view already shows a later status
    // the change is left to the event that carries that one: routing it here as well would tell
    // the later change twice, the first time as this one.
    let planned = match event {
        Event::Message(m) => routing::plan_for_message(graph, &m).await?,
        Event::TaskAdded(t, status, assigned) => {
            statuses.tasks.insert(t.id(), carried(status)?);
            let mut planned = routing::plan_for_task_created(graph, &t).await?;
            planned.extend(assignment(graph, statuses, &t, assigned).await?);
            planned
        }
        Event::TaskUpdated(t, status, assigned) => {
            let current = carried(status)?;
            let mut planned = match statuses.tasks.insert(t.id(), current) {
                Some(previous) if previous != current && t.status().ok() == Some(current) => {
                    let context: Value = t.context()?.into();
                    let actor_key = if current == TaskStatus::InReview { "submitted_by" } else { "accepted_by" };
                    let actor = context.get(actor_key).and_then(Value::as_str).and_then(|s| s.parse::<EntityId>().ok());
                    routing::plan_for_task_status(graph, &t, previous, actor).await?
                }
                _ => vec![],
            };
            planned.extend(assignment(graph, statuses, &t, assigned).await?);
            planned
        }
        Event::Relation(r) => routing::plan_for_relation(graph, &r).await?,
        Event::DecisionAdded(d, status) => {
            statuses.decisions.insert(d.id(), carried(status)?);
            routing::plan_for_decision_created(graph, &d).await?
        }
        Event::DecisionUpdated(d, status) => {
            let current = carried(status)?;
            match statuses.decisions.insert(d.id(), current) {
                // Whoever repealed or superseded it is recorded on it, and is left out.
                Some(previous) if previous != current && d.status().ok() == Some(current) => {
                    let actor = d.closed_by()?.map(|r| r.id()).transpose()?;
                    routing::plan_for_decision_status(graph, &d, previous, actor).await?
                }
                _ => vec![],
            }
        }
        // A change of what a triage agent serves, by an agent naming itself with the role,
        // selecting it, taking a scope or the whole project, coming back with them, succeeding the
        // agent that had them, or giving them up, moves who answers first for some questions: each
        // question asked of no one that no triage agent has heard of reaches the agent that answers
        // first for its scope now (rule 5), in whichever project the question was asked, since a
        // question may ask a scope of another project. A change that leaves what it serves as it
        // was, and the daemon's start, tell no one. The plan reads the graph, so a change undone
        // before the worker reached it tells no one either.
        Event::Principal(p, standing) => {
            let before = statuses.triage.insert(p.id(), standing.clone()).flatten();
            let mut planned = Vec::new();
            if before != standing {
                for project in node.projects().await? {
                    planned.extend(routing::plan_for_waiting_questions(&project).await?);
                }
            }
            planned
        }
    };
    if !planned.is_empty() {
        let ids = routing::apply(graph, &planned).await?;
        info!(count = ids.len(), "notifications made or grown");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ankurah::policy::DEFAULT_CONTEXT;
    use ankurah_storage_sqlite::SqliteStorageEngine;
    use fwd_core::durable;
    use fwd_core::intentions;
    use fwd_core::ops::{self, CreateDecision, CreateTask, MessageContext};
    use fwd_core::rules::{DecisionMove, Verb};

    /// A project alone in a store in memory: the node's records, which routing reads, and the
    /// project's graph.
    async fn project() -> Result<(NodeGraph, ProjectGraph)> {
        let node = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
        let ctx = node.context_async(DEFAULT_CONTEXT).await?;
        Ok((NodeGraph::new(ctx.clone()), ProjectGraph::ensure(ctx, uuid::Uuid::new_v4(), "routing").await?))
    }

    /// How many notifications of `kind` `who` has.
    async fn told(graph: &ProjectGraph, who: EntityId, kind: NotificationType) -> Result<usize> {
        let inbox = ops::inbox(graph, who, false).await?;
        Ok(inbox.iter().filter(|n| n.notification_type().ok() == Some(kind)).count())
    }

    /// Feeds the worker's handler the events the subscriptions would have sent, in order.
    async fn route(node: &NodeGraph, events: Vec<Event>) -> Result<()> {
        let mut statuses = Statuses::default();
        for event in events {
            handle(node, event, &mut statuses).await?;
        }
        Ok(())
    }

    /// A decision proposed, accepted and repealed before the worker reached its creation: the
    /// events carry the statuses the changes arrived with, so the repeal reaches the author of
    /// what cites the decision, once.
    #[tokio::test]
    async fn a_decision_moved_before_the_worker_reached_its_creation_is_told_once() -> Result<()> {
        let (node, graph) = project().await?;
        let daniel = ops::ensure_principal(&graph, "dnorman", "Daniel", PrincipalKind::Human, None).await?;
        let alice =
            ops::ensure_principal(&graph, "impl-alice", "Alice", PrincipalKind::Agent, Some(AgentRole::Implementer))
                .await?;
        let d = ops::create_decision(
            &graph,
            daniel,
            CreateDecision { title: "Cap retries at 30s".into(), propose: true, ..Default::default() },
        )
        .await?;
        let t =
            ops::create_task(&graph, alice, CreateTask { title: "Cap the retry delay".into(), ..Default::default() })
                .await?;
        ops::cite(&graph, alice, t, d, None).await?;
        ops::move_decision(&graph, daniel, d, DecisionMove::Accept, "measured it").await?;
        ops::move_decision(&graph, daniel, d, DecisionMove::Repeal, "the transport retries now").await?;
        // The view is live: it reads Repealed already, whatever each event carries.
        let view: DecisionView = graph.get(d).await?;
        route(
            &node,
            vec![
                Event::DecisionAdded(view.clone(), Some(DecisionStatus::Proposed)),
                Event::DecisionUpdated(view.clone(), Some(DecisionStatus::Accepted)),
                Event::DecisionUpdated(view, Some(DecisionStatus::Repealed)),
            ],
        )
        .await?;
        assert_eq!(told(&graph, alice, NotificationType::DecisionRepealed).await?, 1);
        Ok(())
    }

    /// Attaching a decision to a scope, or detaching it, changes which rulings a scope's work lists
    /// and not the ruling, so it tells nobody (D93): not whoever filed it, ruled on it or rests on
    /// it, and not the project's triage agent.
    #[tokio::test]
    async fn attaching_a_decision_to_a_scope_or_detaching_it_tells_nobody() -> Result<()> {
        let (node, graph) = project().await?;
        let daniel = ops::ensure_principal(&graph, "dnorman", "Daniel", PrincipalKind::Human, None).await?;
        let alice =
            ops::ensure_principal(&graph, "impl-alice", "Alice", PrincipalKind::Agent, Some(AgentRole::Implementer))
                .await?;
        let triage = ops::add_principal(
            &graph,
            "triage-bot",
            Some(AgentRole::Triage),
            Some(ops::Serves::ProjectWide),
            None,
            None,
            None,
        )
        .await?;
        let scope =
            ops::create_scope(&graph, alice, ops::CreateScope { title: "Retry work".into(), ..Default::default() })
                .await?;
        let ruling =
            CreateDecision { title: "Cap retries at 30s".into(), decided_by: Some(daniel), ..Default::default() };
        let d = ops::create_decision(&graph, triage, ruling).await?;
        let t =
            ops::create_task(&graph, alice, CreateTask { title: "Cap the retry delay".into(), ..Default::default() })
                .await?;
        ops::cite(&graph, alice, t, d, None).await?;
        let view: DecisionView = graph.get(d).await?;
        let mut statuses = Statuses::default();
        handle(&node, Event::DecisionAdded(view.clone(), Some(DecisionStatus::Accepted)), &mut statuses).await?;
        ops::attach_decision(&graph, daniel, d, scope).await?;
        handle(&node, Event::DecisionUpdated(view.clone(), Some(DecisionStatus::Accepted)), &mut statuses).await?;
        ops::detach_decision(&graph, alice, d).await?;
        handle(&node, Event::DecisionUpdated(view, Some(DecisionStatus::Accepted)), &mut statuses).await?;
        for who in [daniel, alice, triage] {
            assert!(ops::inbox(&graph, who, false).await?.is_empty(), "no one hears of it");
        }
        Ok(())
    }

    /// A task claimed and submitted before the worker reached its creation: the submission asks
    /// its creator for a review, once.
    #[tokio::test]
    async fn a_task_moved_before_the_worker_reached_its_creation_is_told_once() -> Result<()> {
        let (node, graph) = project().await?;
        let daniel = ops::ensure_principal(&graph, "dnorman", "Daniel", PrincipalKind::Human, None).await?;
        let alice =
            ops::ensure_principal(&graph, "impl-alice", "Alice", PrincipalKind::Agent, Some(AgentRole::Implementer))
                .await?;
        let scope =
            ops::create_scope(&graph, alice, ops::CreateScope { title: "Retry work".into(), ..Default::default() })
                .await?;
        let t = ops::create_task(
            &graph,
            daniel,
            CreateTask { title: "Retry on disconnect".into(), needs_review: true, ..Default::default() },
        )
        .await?;
        ops::claim(&graph, alice, t, scope).await?;
        ops::transition(&graph, alice, t, Verb::Submit, Some("commit 1, tests green")).await?;
        let view: TaskView = graph.get(t).await?;
        let unassigned = Assigned { assignee: Some(None), by: None };
        let hers = Assigned { assignee: Some(Some(alice)), by: Some(alice.to_base64()) };
        route(
            &node,
            vec![
                Event::TaskAdded(view.clone(), Some(TaskStatus::Open), unassigned),
                Event::TaskUpdated(view.clone(), Some(TaskStatus::InProgress), hers.clone()),
                Event::TaskUpdated(view, Some(TaskStatus::InReview), hers),
            ],
        )
        .await?;
        assert_eq!(told(&graph, daniel, NotificationType::ReviewRequested).await?, 1);
        assert_eq!(
            told(&graph, alice, NotificationType::TaskAssigned).await?,
            0,
            "starting it herself is no news to her"
        );
        Ok(())
    }

    /// Rule 7: a task's new assignee is told once, whoever else changes the task after; an
    /// assignment that existed when routing started, one its assignee made and an unassignment
    /// tell no one.
    #[tokio::test]
    async fn a_new_assignee_is_told_once_and_an_old_assignment_never() -> Result<()> {
        let (node, graph) = project().await?;
        let daniel = ops::ensure_principal(&graph, "dnorman", "Daniel", PrincipalKind::Human, None).await?;
        let alice =
            ops::ensure_principal(&graph, "impl-alice", "Alice", PrincipalKind::Agent, Some(AgentRole::Implementer))
                .await?;
        let bob = ops::ensure_principal(&graph, "impl-bob", "Bob", PrincipalKind::Agent, Some(AgentRole::Implementer))
            .await?;
        let new_task = |title: &str| {
            let (graph, title) = (graph.clone(), title.to_string());
            async move { ops::create_task(&graph, daniel, CreateTask { title, ..Default::default() }).await }
        };
        // Assigned before routing started: the snapshot seeds the cache, and a later edit of the
        // task that leaves the assignee alone tells no one.
        let old = new_task("Assigned last week").await?;
        ops::assign(&graph, daniel, old, Some(alice)).await?;
        let mut statuses = Statuses::default();
        for t in graph.all::<TaskView>().await? {
            statuses.tasks.insert(t.id(), t.status()?);
            statuses.assignees.insert(t.id(), ops::assignee_of(&t)?);
        }
        ops::amend(
            &graph,
            old,
            ops::Amend { title: Some("Assigned last week, retitled".into()), ..Default::default() },
        )
        .await?;
        let view: TaskView = graph.get(old).await?;
        handle(&node, Event::TaskUpdated(view.clone(), Some(TaskStatus::Open), Assigned::of(&view)), &mut statuses)
            .await?;
        assert_eq!(told(&graph, alice, NotificationType::TaskAssigned).await?, 0);

        // Daniel assigns a new task to Alice: she hears once, however many changes follow.
        let fresh = new_task("Retry on disconnect").await?;
        let view: TaskView = graph.get(fresh).await?;
        handle(&node, Event::TaskAdded(view.clone(), Some(TaskStatus::Open), Assigned::of(&view)), &mut statuses)
            .await?;
        ops::assign(&graph, daniel, fresh, Some(alice)).await?;
        for _ in 0..2 {
            handle(&node, Event::TaskUpdated(view.clone(), Some(TaskStatus::Open), Assigned::of(&view)), &mut statuses)
                .await?;
        }
        assert_eq!(told(&graph, alice, NotificationType::TaskAssigned).await?, 1);
        let reason = ops::inbox(&graph, alice, true).await?;
        assert_eq!(serde_json::Value::from(reason[0].originator()?)["why"], "assignee");
        // Reassigned to Bob: Bob hears; Daniel, who did it, does not.
        ops::assign(&graph, daniel, fresh, Some(bob)).await?;
        handle(&node, Event::TaskUpdated(view.clone(), Some(TaskStatus::Open), Assigned::of(&view)), &mut statuses)
            .await?;
        assert_eq!(told(&graph, bob, NotificationType::TaskAssigned).await?, 1);
        assert_eq!(told(&graph, daniel, NotificationType::TaskAssigned).await?, 0);
        // Unassigned, as the page's assignee control does before it assigns anyone else: no one
        // hears. Assigned to Alice again: she hears once more.
        ops::assign(&graph, daniel, fresh, None).await?;
        handle(&node, Event::TaskUpdated(view.clone(), Some(TaskStatus::Open), Assigned::of(&view)), &mut statuses)
            .await?;
        for (principal, before) in [(alice, 1), (bob, 1), (daniel, 0)] {
            assert_eq!(told(&graph, principal, NotificationType::TaskAssigned).await?, before);
        }
        ops::assign(&graph, daniel, fresh, Some(alice)).await?;
        handle(&node, Event::TaskUpdated(view.clone(), Some(TaskStatus::Open), Assigned::of(&view)), &mut statuses)
            .await?;
        assert_eq!(told(&graph, alice, NotificationType::TaskAssigned).await?, 2);
        Ok(())
    }

    /// Rule 10: a step and its first comment reach the task's assignee as one notification,
    /// whichever of their events the worker reaches first, and an event delivered again adds
    /// nothing to it.
    #[tokio::test]
    async fn a_step_and_its_comment_are_one_notification_in_either_order() -> Result<()> {
        let (node, graph) = project().await?;
        let daniel = ops::ensure_principal(&graph, "dnorman", "Daniel", PrincipalKind::Human, None).await?;
        let alice =
            ops::ensure_principal(&graph, "impl-alice", "Alice", PrincipalKind::Agent, Some(AgentRole::Implementer))
                .await?;
        let review = ops::create_task(
            &graph,
            alice,
            CreateTask { title: "Review: the retry loop".into(), ..Default::default() },
        )
        .await?;
        ops::assign(&graph, alice, review, Some(daniel)).await?;
        let highlight = EntityId::random();
        let edge = ops::add_step(&graph, alice, review, highlight).await?;
        let on = MessageContext { anchor_id: Some(highlight), ..Default::default() };
        let comment = ops::post_message(&graph, alice, "look here", MessagePriority::Next, on).await?;
        let step: RelationView = graph.get(edge).await?;
        let said: (PlacementView, MessageParts) = graph.get(comment).await?;
        route(
            &node,
            vec![
                Event::Message(said.clone()),
                Event::Relation(step.clone()),
                Event::Relation(step),
                Event::Message(said),
            ],
        )
        .await?;
        let inbox = ops::inbox(&graph, daniel, true).await?;
        assert_eq!(inbox.len(), 1, "{inbox:?}");
        let batch = routing::batch_of(&inbox[0].originator()?.into()).expect("it lists what it holds");
        assert_eq!((batch.task, batch.steps(), batch.comments()), (review, 1, 1));
        Ok(())
    }

    /// An intention withdrawn by the person whose words it is in reaches the agent it is assigned
    /// to as an unread notice, through the comment the withdrawal wrote, which the hook gives the
    /// agent before its next step; the person, who withdrew it, hears nothing of it.
    #[tokio::test]
    async fn a_withdrawn_intention_is_an_unread_notice_for_the_agent_it_is_assigned_to() -> Result<()> {
        let (node, graph) = project().await?;
        let daniel = ops::ensure_principal(&graph, "dnorman", "Daniel", PrincipalKind::Human, None).await?;
        let alice =
            ops::ensure_principal(&graph, "impl-alice", "Alice", PrincipalKind::Agent, Some(AgentRole::Implementer))
                .await?;
        let words = "The list stays where I left it.".to_string();
        let it = intentions::create(&graph, alice, "Readers keep their place", words, Some(daniel)).await?;
        intentions::assign(&graph, alice, &it, alice).await?;
        intentions::withdraw(&graph, daniel, &it, "not my intention", None, None).await?;
        let comment = graph.all::<(PlacementView, MessageParts)>().await?.pop().expect("the withdrawal's comment");
        route(&node, vec![Event::Message(comment)]).await?;
        let unread = ops::inbox(&graph, alice, true).await?;
        assert_eq!(unread.len(), 1);
        assert_eq!(unread[0].notification_type()?, NotificationType::IntentionCommented);
        assert!(ops::inbox(&graph, daniel, false).await?.is_empty(), "the person withdrew it");
        Ok(())
    }

    /// `who` asks no one in particular, of no scope, as `fwd ask` without `--to` does where it finds
    /// no scope.
    async fn ask(graph: &ProjectGraph, who: EntityId, text: &str) -> Result<EntityId> {
        ask_in(graph, who, text, None).await
    }

    /// `who` asks no one in particular, of `scope`, as `fwd ask --scope` does.
    async fn ask_in(graph: &ProjectGraph, who: EntityId, text: &str, scope: Option<EntityId>) -> Result<EntityId> {
        let asked = MessageContext { asks_project: true, asks_scope: scope, ..Default::default() };
        ops::post_message(graph, who, text, MessagePriority::Now, asked).await
    }

    /// The triage agent that answers first for `scope`, or for what concerns no scope when it is
    /// none (`ops::front_line`).
    async fn front(graph: &ProjectGraph, scope: Option<EntityId>) -> Result<Option<EntityId>> {
        Ok(ops::triage_for(graph, scope).await?.map(|f| f.agent))
    }

    /// The event a new message sends.
    async fn message(graph: &ProjectGraph, id: EntityId) -> Result<Event> {
        Ok(Event::Message(graph.get(id).await?))
    }

    /// The event a principal's change sends, read as the change arrives.
    async fn principal(graph: &ProjectGraph, id: EntityId) -> Result<Event> {
        let view: PrincipalView = graph.get(id).await?;
        let standing = ops::triage_standing(&view);
        Ok(Event::Principal(view, standing))
    }

    /// The questions `who` has been asked, read or not, each with why, in the order of their ids,
    /// which [`in_order`] gives the questions a test expects: what reaches whom is the test's
    /// subject, not the order of clocks that may read alike.
    async fn asked(graph: &ProjectGraph, who: EntityId) -> Result<Vec<(EntityId, String)>> {
        let mut found = Vec::new();
        for n in ops::inbox(graph, who, false).await? {
            if n.notification_type()? != NotificationType::QuestionAsked {
                continue;
            }
            let originator: Value = n.originator()?.into();
            let question: EntityId = originator["message_id"].as_str().expect("it names its question").parse()?;
            found.push((question, originator["why"].as_str().unwrap_or_default().to_string()));
        }
        Ok(in_order(found))
    }

    /// `questions` in the order of their ids, as [`asked`] gives them.
    fn in_order(mut questions: Vec<(EntityId, String)>) -> Vec<(EntityId, String)> {
        questions.sort();
        questions
    }

    /// `who` reads every notification it has.
    async fn read_all(graph: &ProjectGraph, who: EntityId) -> Result<()> {
        let unread: Vec<EntityId> = ops::inbox(graph, who, true).await?.iter().map(|n| n.id()).collect();
        ops::set_notification_status(graph, &unread, NotificationStatus::Read).await
    }

    /// Triage per scope (docs/DECISIONS.md, D122): two triage agents in one project, one per scope,
    /// each hear only the questions asked of their own scope; a question asked of a scope no agent
    /// serves, or of no scope, while no agent serves the whole project, reaches no one and waits;
    /// the agent that takes that scope hears of its question then, once, and of no other, and the
    /// agent endorsed for the whole project of the one asked of no scope; an agent that gives its
    /// scope up leaves the scope's next questions to the agent that serves the whole project.
    #[tokio::test]
    async fn each_scopes_questions_reach_its_own_triage_agent_or_wait_for_one() -> Result<()> {
        let (node, graph) = project().await?;
        let daniel = ops::ensure_principal(&graph, "dnorman", "Daniel", PrincipalKind::Human, None).await?;
        let scope = |title: &str| {
            let (graph, title) = (graph.clone(), title.to_string());
            async move { ops::create_scope(&graph, daniel, ops::CreateScope { title, ..Default::default() }).await }
        };
        let (replication, storage, docs) = (scope("Replication").await?, scope("Storage").await?, scope("Docs").await?);
        let mut statuses = Statuses::seed(&node).await?;
        let triage = |question: EntityId| (question, "triage".to_string());
        let a = ops::add_principal(
            &graph,
            "triage-a",
            Some(AgentRole::Triage),
            Some(ops::Serves::Scope(replication)),
            None,
            None,
            None,
        )
        .await?;
        let b = ops::add_principal(
            &graph,
            "triage-b",
            Some(AgentRole::Triage),
            Some(ops::Serves::Scope(storage)),
            None,
            None,
            None,
        )
        .await?;
        for p in [a, b] {
            handle(&node, principal(&graph, p).await?, &mut statuses).await?;
        }
        let in_replication = ask_in(&graph, daniel, "does the relay replicate?", Some(replication)).await?;
        let in_storage = ask_in(&graph, daniel, "is SQLite enough?", Some(storage)).await?;
        let in_docs = ask_in(&graph, daniel, "who writes the primer?", Some(docs)).await?;
        let of_no_scope = ask(&graph, daniel, "who takes the release?").await?;
        for q in [in_replication, in_storage, in_docs, of_no_scope] {
            handle(&node, message(&graph, q).await?, &mut statuses).await?;
        }
        assert_eq!(asked(&graph, a).await?, vec![triage(in_replication)]);
        assert_eq!(asked(&graph, b).await?, vec![triage(in_storage)]);
        // triage-b takes Docs as well, and hears of the question that waited there, and no other.
        ops::serve(&graph, "triage-b", ops::Serves::Scope(docs)).await?;
        handle(&node, principal(&graph, b).await?, &mut statuses).await?;
        assert_eq!(asked(&graph, b).await?, in_order(vec![triage(in_storage), triage(in_docs)]));
        // An agent endorsed for the whole project hears of the question asked of no scope.
        let whole = ops::add_principal(
            &graph,
            "triage-all",
            Some(AgentRole::Triage),
            Some(ops::Serves::ProjectWide),
            None,
            None,
            None,
        )
        .await?;
        handle(&node, principal(&graph, whole).await?, &mut statuses).await?;
        assert_eq!(asked(&graph, whole).await?, vec![triage(of_no_scope)]);
        // triage-a gives Replication up: the scope's next question reaches the agent that serves
        // the whole project, and triage-a keeps the one it was told of.
        ops::stop_serving(&graph, "triage-a", ops::Serves::Scope(replication)).await?;
        handle(&node, principal(&graph, a).await?, &mut statuses).await?;
        let later = ask_in(&graph, daniel, "and the notifications?", Some(replication)).await?;
        handle(&node, message(&graph, later).await?, &mut statuses).await?;
        assert_eq!(asked(&graph, whole).await?, in_order(vec![triage(of_no_scope), triage(later)]));
        assert_eq!(asked(&graph, a).await?, vec![triage(in_replication)]);
        Ok(())
    }

    /// Rule 5: a question asked of no scope while no agent serves the whole project reaches no one,
    /// and waits; the agent that comes to serve the whole project is told of it then, once, with why
    /// triage, whether it names itself with the role, selects it, or succeeds a triage agent retired
    /// before the question was asked (task 5RoOJZl9). A change that leaves what it serves as it was
    /// tells it nothing more. Of the questions a triage agent retired with no successor was told of,
    /// one it read is not told again, and one it left unread, in an inbox no agent reads now, is.
    #[tokio::test]
    async fn a_question_that_waited_for_triage_reaches_the_agent_that_takes_it_once() -> Result<()> {
        let (node, graph) = project().await?;
        let daniel = ops::ensure_principal(&graph, "dnorman", "Daniel", PrincipalKind::Human, None).await?;
        let alice =
            ops::add_principal(&graph, "impl-alice", Some(AgentRole::Implementer), None, None, None, None).await?;
        let mut statuses = Statuses::seed(&node).await?;
        let triage = |question: EntityId| (question, "triage".to_string());

        // An agent names itself with the role.
        let first = ask(&graph, daniel, "who takes the TLS part?").await?;
        handle(&node, message(&graph, first).await?, &mut statuses).await?;
        let bot = ops::add_principal(
            &graph,
            "triage-1",
            Some(AgentRole::Triage),
            Some(ops::Serves::ProjectWide),
            None,
            None,
            None,
        )
        .await?;
        handle(&node, principal(&graph, bot).await?, &mut statuses).await?;
        assert_eq!(asked(&graph, bot).await?, vec![triage(first)]);
        // Given a display name, it holds triage still, and hears nothing more.
        ops::add_principal(&graph, "triage-1", None, None, Some("Triage"), Some(bot), None).await?;
        handle(&node, principal(&graph, bot).await?, &mut statuses).await?;
        assert_eq!(asked(&graph, bot).await?, vec![triage(first)]);

        // It reads the first question, is asked a second, and is retired before it reads that one;
        // a third waits. Alice selects triage, and hears of the second and the third.
        read_all(&graph, bot).await?;
        let second = ask(&graph, daniel, "is Windows in scope?").await?;
        handle(&node, message(&graph, second).await?, &mut statuses).await?;
        ops::retire_principal(&graph, "triage-1").await?;
        handle(&node, principal(&graph, bot).await?, &mut statuses).await?;
        let third = ask(&graph, daniel, "who reviews the connector?").await?;
        handle(&node, message(&graph, third).await?, &mut statuses).await?;
        ops::set_role(&graph, "impl-alice", AgentRole::Triage, Some(ops::Serves::ProjectWide)).await?;
        handle(&node, principal(&graph, alice).await?, &mut statuses).await?;
        assert_eq!(asked(&graph, alice).await?, in_order(vec![triage(second), triage(third)]));

        // Alice reads them and is retired; a fourth waits; triage-4 succeeds her, and hears of it.
        read_all(&graph, alice).await?;
        ops::retire_principal(&graph, "impl-alice").await?;
        handle(&node, principal(&graph, alice).await?, &mut statuses).await?;
        let fourth = ask(&graph, daniel, "does the daemon restart on update?").await?;
        handle(&node, message(&graph, fourth).await?, &mut statuses).await?;
        let heir = ops::add_successor(&graph, "triage-4", None, None, None, None, None, "impl-alice").await?.successor;
        handle(&node, principal(&graph, alice).await?, &mut statuses).await?;
        handle(&node, principal(&graph, heir).await?, &mut statuses).await?;
        assert_eq!(asked(&graph, heir).await?, vec![triage(fourth)]);
        Ok(())
    }

    /// A successor carries on its predecessor's job, its unread notifications with it
    /// (`ops::succeed_principal`), so a question the triage agent it succeeded was told of never
    /// reaches it a second time: not one that agent left unread, which moved to it, nor one it read.
    #[tokio::test]
    async fn a_successor_is_not_told_again_of_a_question_its_predecessor_was_told_of() -> Result<()> {
        let (node, graph) = project().await?;
        let daniel = ops::ensure_principal(&graph, "dnorman", "Daniel", PrincipalKind::Human, None).await?;
        let mut statuses = Statuses::seed(&node).await?;
        let triage = |question: EntityId| (question, "triage".to_string());
        let waited = ask(&graph, daniel, "who takes the TLS part?").await?;
        handle(&node, message(&graph, waited).await?, &mut statuses).await?;
        let first = ops::add_principal(
            &graph,
            "triage-1",
            Some(AgentRole::Triage),
            Some(ops::Serves::ProjectWide),
            None,
            None,
            None,
        )
        .await?;
        handle(&node, principal(&graph, first).await?, &mut statuses).await?;
        let held = ask(&graph, daniel, "is Windows in scope?").await?;
        handle(&node, message(&graph, held).await?, &mut statuses).await?;
        assert_eq!(asked(&graph, first).await?, in_order(vec![triage(waited), triage(held)]));

        // triage-2 succeeds it, unread: both questions move to triage-2, and neither is told again.
        let second = ops::add_successor(&graph, "triage-2", None, None, None, None, None, "triage-1").await?.successor;
        for p in [first, second] {
            handle(&node, principal(&graph, p).await?, &mut statuses).await?;
        }
        assert_eq!(asked(&graph, second).await?, in_order(vec![triage(waited), triage(held)]));

        // It reads them, and Bob, an implementer, succeeds it: he hears of neither.
        read_all(&graph, second).await?;
        let bob = ops::add_principal(&graph, "impl-bob", Some(AgentRole::Implementer), None, None, None, None).await?;
        handle(&node, principal(&graph, bob).await?, &mut statuses).await?;
        ops::succeed_principal(&graph, "triage-2", bob).await?;
        for p in [second, bob] {
            handle(&node, principal(&graph, p).await?, &mut statuses).await?;
        }
        assert_eq!(front(&graph, None).await?, Some(bob), "Bob serves the whole project in its place");
        assert_eq!(asked(&graph, bob).await?, vec![]);
        Ok(())
    }

    /// The daemon's start tells no one: the agent that holds triage then is not told of the
    /// questions that waited before it took the role, since only a change after the start is news.
    /// An agent that gives triage up is told nothing, and one that takes it again after the start is
    /// told of the questions that wait still; one retired and brought back reads its inbox again,
    /// which holds them, and is not told of them twice.
    #[tokio::test]
    async fn the_triage_agent_at_the_start_is_told_only_when_it_takes_the_role_again() -> Result<()> {
        let (node, graph) = project().await?;
        let daniel = ops::ensure_principal(&graph, "dnorman", "Daniel", PrincipalKind::Human, None).await?;
        let waited = ask(&graph, daniel, "who takes the TLS part?").await?;
        let bot = ops::add_principal(
            &graph,
            "triage-bot",
            Some(AgentRole::Triage),
            Some(ops::Serves::ProjectWide),
            None,
            None,
            None,
        )
        .await?;
        // The daemon starts with the agent holding triage: a change of it after the start tells it
        // nothing.
        let mut statuses = Statuses::seed(&node).await?;
        ops::add_principal(&graph, "triage-bot", None, None, Some("Triage"), Some(bot), None).await?;
        handle(&node, principal(&graph, bot).await?, &mut statuses).await?;
        assert_eq!(asked(&graph, bot).await?, vec![]);
        // It gives triage up, and hears nothing; it takes it again, and hears of the question.
        ops::set_role(&graph, "triage-bot", AgentRole::Implementer, None).await?;
        handle(&node, principal(&graph, bot).await?, &mut statuses).await?;
        assert_eq!(asked(&graph, bot).await?, vec![]);
        ops::set_role(&graph, "triage-bot", AgentRole::Triage, Some(ops::Serves::ProjectWide)).await?;
        handle(&node, principal(&graph, bot).await?, &mut statuses).await?;
        assert_eq!(asked(&graph, bot).await?, vec![(waited, "triage".to_string())]);
        // Retired, it leaves the question unread in an inbox no agent reads; brought back with its
        // role, it reads that inbox again, and hears of the question no second time.
        ops::retire_principal(&graph, "triage-bot").await?;
        handle(&node, principal(&graph, bot).await?, &mut statuses).await?;
        ops::add_principal(&graph, "triage-bot", None, None, None, Some(bot), None).await?;
        handle(&node, principal(&graph, bot).await?, &mut statuses).await?;
        assert_eq!(front(&graph, None).await?, Some(bot));
        assert_eq!(asked(&graph, bot).await?, vec![(waited, "triage".to_string())]);
        Ok(())
    }

    /// A question written as an agent takes triage reaches it once, whichever of the two changes
    /// the worker reaches first: when the agent's comes first, the questions that waited, read from
    /// the graph, hold the question already, and its own plan then leaves the agent out; when the
    /// question's comes first, its plan finds the agent holding triage, and the questions that
    /// waited then leave it out.
    #[tokio::test]
    async fn a_question_written_as_an_agent_takes_triage_reaches_it_once() -> Result<()> {
        let (node, graph) = project().await?;
        let daniel = ops::ensure_principal(&graph, "dnorman", "Daniel", PrincipalKind::Human, None).await?;
        let mut statuses = Statuses::seed(&node).await?;
        let first = ops::add_principal(
            &graph,
            "triage-1",
            Some(AgentRole::Triage),
            Some(ops::Serves::ProjectWide),
            None,
            None,
            None,
        )
        .await?;
        let early = ask(&graph, daniel, "who takes the TLS part?").await?;
        handle(&node, principal(&graph, first).await?, &mut statuses).await?;
        handle(&node, message(&graph, early).await?, &mut statuses).await?;
        assert_eq!(asked(&graph, first).await?, vec![(early, "triage".to_string())]);

        read_all(&graph, first).await?;
        ops::retire_principal(&graph, "triage-1").await?;
        handle(&node, principal(&graph, first).await?, &mut statuses).await?;
        let late = ask(&graph, daniel, "is Windows in scope?").await?;
        let second = ops::add_principal(
            &graph,
            "triage-2",
            Some(AgentRole::Triage),
            Some(ops::Serves::ProjectWide),
            None,
            None,
            None,
        )
        .await?;
        handle(&node, message(&graph, late).await?, &mut statuses).await?;
        handle(&node, principal(&graph, second).await?, &mut statuses).await?;
        assert_eq!(asked(&graph, second).await?, vec![(late, "triage".to_string())]);
        Ok(())
    }

    /// The notifications `recipient` is given in `graph`'s project, each as it arrives.
    fn arrivals(
        graph: &ProjectGraph,
        recipient: EntityId,
    ) -> Result<(
        mpsc::UnboundedReceiver<NotificationView>,
        LiveQuery<NotificationView>,
        ankurah::signals::SubscriptionGuard,
    )> {
        let to_them = fwd_core::query::with_id("recipient = ?", recipient)?;
        let query: LiveQuery<NotificationView> = graph.query(to_them)?.into();
        let (tx, arrived) = mpsc::unbounded_channel();
        let guard = query.subscribe(move |changes: ChangeSet<NotificationView>| {
            for n in changes.added() {
                let _ = tx.send(n);
            }
        });
        Ok((arrived, query, guard))
    }

    /// The one service, started over a node that holds alpha and beta. A task whose project
    /// changes, here by a raw write of its `project` that stands in for the move, is an update the
    /// service knows already: the change tells no one, though the task is assigned and was filed
    /// from another's message, which a task arriving anew would tell its assignee and that message's
    /// author;
    /// and the task's next status change, made in beta, is routed from the status the service held
    /// for it before the change, so that finishing it tells the assignee of the task in alpha that
    /// waits on it, once, in alpha's inbox, and no one else.
    #[tokio::test]
    async fn a_task_whose_project_changes_tells_no_one_and_its_next_change_is_routed_from_what_was_known() -> Result<()>
    {
        let store = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
        let ctx = store.context_async(DEFAULT_CONTEXT).await?;
        let alpha = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "alpha").await?;
        let beta = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "beta").await?;
        let daniel = ops::ensure_principal(&alpha, "dnorman", "Daniel", PrincipalKind::Human, None).await?;
        let alice =
            ops::add_principal(&alpha, "impl-alice", Some(AgentRole::Implementer), None, None, None, None).await?;
        let bob = ops::add_principal(&alpha, "impl-bob", Some(AgentRole::Implementer), None, None, None, None).await?;
        let their_daniel = ops::ensure_principal(&beta, "dnorman", "Daniel", PrincipalKind::Human, None).await?;
        let found =
            ops::post_message(&alpha, alice, "the connector drops", MessagePriority::Next, MessageContext::default())
                .await?;
        let spec = CreateTask { title: "Ship the connector".into(), from: Some(found), ..Default::default() };
        let moving = ops::create_task(&alpha, daniel, spec).await?;
        ops::assign(&alpha, daniel, moving, Some(bob)).await?;
        let spec = CreateTask { title: "Use the connector".into(), after: vec![moving], ..Default::default() };
        let waiting = ops::create_task(&alpha, daniel, spec).await?;
        ops::assign(&alpha, daniel, waiting, Some(alice)).await?;
        let node = NodeGraph::new(ctx.clone());
        let _routing = start(node.clone()).await?;
        let made_before = node.all::<NotificationView>().await?.len();
        let (mut alices, _query, _guard) = arrivals(&alpha, alice)?;

        let trx = ctx.begin();
        let view = ctx.get::<Task>(moving).await?;
        view.edit(&trx)?.project()?.set(&beta.project())?;
        trx.commit().await?;
        assert!(beta.get::<TaskView>(moving).await.is_ok(), "the task is beta's now");
        ops::transition(&beta, their_daniel, moving, Verb::Done, None).await?;
        // The service handles one change after another, the project's before the status's, so once
        // the status's notification has arrived, any the project's change made has too. The minute
        // only detects a notification that never comes.
        let told = tokio::time::timeout(std::time::Duration::from_secs(60), alices.recv())
            .await?
            .ok_or_else(|| anyhow!("the inbox's query ended"))?;
        assert_eq!(told.notification_type()?, NotificationType::TaskUnblocked);
        assert_eq!(Value::from(told.target()?)["id"], waiting.to_base64());
        let made = node.all::<NotificationView>().await?;
        assert_eq!(made.len(), made_before + 1, "the finish told her, and nothing told anyone else: {made:?}");
        Ok(())
    }

    /// A hold's comment is delivered as it is written, to the task's assignee and to whomever the reason
    /// names. A release delivers nothing: what the hold told stays as it was, and no one is told of it again.
    #[tokio::test]
    async fn a_hold_is_told_as_it_is_made_and_its_release_tells_no_one() -> Result<()> {
        let (node, graph) = project().await?;
        let omar = ops::ensure_principal(&graph, "omar", "Omar", PrincipalKind::Human, None).await?;
        let ines = ops::ensure_principal(&graph, "ines", "Ines", PrincipalKind::Human, None).await?;
        let bob = ops::add_principal(&graph, "impl-bob", Some(AgentRole::Implementer), None, None, None, None).await?;
        let spec = CreateTask { title: "Name the page".into(), ..Default::default() };
        let task = ops::create_task(&graph, omar, spec).await?;
        ops::assign(&graph, omar, task, Some(bob)).await?;
        let _routing = start(node.clone()).await?;
        let (mut bobs, bobs_query, _bobs_guard) = arrivals(&graph, bob)?;
        let (mut iness, iness_query, _iness_guard) = arrivals(&graph, ines)?;
        // What comes before a query has its first results is among them, and not heard as an arrival.
        bobs_query.wait_initialized().await?;
        iness_query.wait_initialized().await?;
        // The minute only detects a notification that never comes.
        let next = async |arrived: &mut mpsc::UnboundedReceiver<NotificationView>| {
            let told = tokio::time::timeout(std::time::Duration::from_secs(60), arrived.recv()).await?;
            told.ok_or_else(|| anyhow!("the inbox's query ended"))
        };
        // What a second delivery of a notification would change of it.
        let stands = |n: &NotificationView| -> Result<(NotificationStatus, Option<i64>, Value)> {
            Ok((n.status()?, n.updated()?, n.originator()?.into()))
        };
        let made = async || -> Result<HashMap<EntityId, _>> {
            node.all::<NotificationView>().await?.iter().map(|n| Ok((n.id(), stands(n)?))).collect()
        };

        ops::hold(&graph, omar, task, "waits for @ines to rule on the name").await?;
        assert_eq!(next(&mut bobs).await?.notification_type()?, NotificationType::TaskCommented);
        assert_eq!(next(&mut iness).await?.notification_type()?, NotificationType::Mentioned);
        let mut expected = made().await?;
        assert_eq!(expected.len(), 2, "one for each of them: {expected:?}");

        ops::release(&graph, task).await?;
        // The service handles one change after another, so once this message has arrived, whatever the
        // release told has too.
        let on_nothing = MessageContext::default();
        ops::post_message(&graph, omar, "@ines, the page is free", MessagePriority::Next, on_nothing).await?;
        let last = next(&mut iness).await?;
        expected.insert(last.id(), stands(&last)?);
        assert_eq!(made().await?, expected);
        Ok(())
    }

    /// A task whose own entity an update gives a `Placement` and the Commons' `Created`, which no task
    /// carries, comes to match a standing query over the two, and the change set adds it as it adds a
    /// record made with them; routing takes only the record made.
    #[tokio::test]
    async fn a_record_that_an_update_gives_a_querys_components_is_added_but_only_a_record_made_is_routed() -> Result<()>
    {
        use ankurah::property::Ref;
        use ankurah_commons::property::Timestamp;
        use ankurah_commons::records::{Created, CreatedView};
        let store = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
        let ctx = store.context_async(DEFAULT_CONTEXT).await?;
        let graph = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "routing").await?;
        let ines = ops::ensure_principal(&graph, "ines", "Ines", PrincipalKind::Human, None).await?;
        let spec = CreateTask { title: "Cap the retry delay".into(), ..Default::default() };
        let old = ops::create_task(&graph, ines, spec).await?;
        let created = Created { created: Timestamp::from_unix_millis(fwd_core::now_ms()), by: Ref::new(ines) };

        let query = ctx.query::<(Placement, Created)>("true")?;
        query.wait_initialized().await?;
        let (tx, mut changes) = mpsc::unbounded_channel();
        let _guard = query.subscribe(move |cs: ChangeSet<(PlacementView, CreatedView)>| {
            let ids = |found: Vec<(PlacementView, CreatedView)>| found.iter().map(|(p, _)| p.id()).collect::<Vec<_>>();
            let _ = tx.send((ids(cs.added()), ids(made(&cs))));
        });
        let task: TaskView = graph.get(old).await?;
        let trx = graph.begin();
        trx.edit(&task)?.add_components((Placement { project: trx.project() }, created.clone())).await?;
        trx.commit().await?;
        let trx = graph.begin();
        let fresh = trx.create(&(Placement { project: trx.project() }, created)).await?.0.id();
        trx.commit().await?;

        // The minute only detects a change that never comes.
        let (mut added, mut routed) = (Vec::new(), Vec::new());
        while !(added.contains(&old) && added.contains(&fresh)) {
            let (a, m) = tokio::time::timeout(std::time::Duration::from_secs(60), changes.recv())
                .await?
                .ok_or_else(|| anyhow!("the query ended"))?;
            added.extend(a);
            routed.extend(m);
        }
        assert_eq!(routed, vec![fresh]);
        Ok(())
    }

    /// A message's first edit and its first resolving, each of which gives it a component it did not carry,
    /// are changes of a message the standing query holds: routing takes the message once, as it is
    /// posted, and neither of the two.
    #[tokio::test]
    async fn a_message_is_routed_as_it_is_posted_and_not_as_it_is_edited_or_resolved() -> Result<()> {
        let (node, graph) = project().await?;
        let ines = ops::ensure_principal(&graph, "ines", "Ines", PrincipalKind::Human, None).await?;
        let query = node.query_all::<(PlacementView, MessageParts)>()?;
        query.wait_initialized().await?;
        let (tx, mut changes) = mpsc::unbounded_channel();
        let _guard = query.subscribe(move |cs: ChangeSet<(PlacementView, MessageParts)>| {
            let routed: Vec<EntityId> = made(&cs).iter().map(|(placement, _)| placement.id()).collect();
            let _ = tx.send((routed, cs.updated().len()));
        });
        let about_nothing = MessageContext::default();
        let posted = ops::post_message(&graph, ines, "Name the page.", MessagePriority::Next, about_nothing).await?;
        ops::edit_message(&graph, ines, posted, "Name each page.").await?;
        ops::resolve_message(&graph, ines, posted).await?;

        // The minute only detects a change that never comes.
        let (mut routed, mut updates) = (Vec::new(), 0);
        while updates < 2 {
            let (made, updated) = tokio::time::timeout(std::time::Duration::from_secs(60), changes.recv())
                .await?
                .ok_or_else(|| anyhow!("the query ended"))?;
            routed.extend(made);
            updates += updated;
        }
        assert_eq!(routed, vec![posted]);
        Ok(())
    }
}
