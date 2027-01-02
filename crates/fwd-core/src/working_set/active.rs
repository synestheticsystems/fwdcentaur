//! What is active for whoever asks: what an agent, a session or a person is at work on now, by the ids
//! of the records, for a reader that leans toward them. It finds the tasks and the questions as the
//! person's view of a session does ([`super::read_session`]), and takes one for unreadable by the same
//! values, so that the two agree on what a session has in hand; but it gives ids alone, so it reads
//! nothing that only names or shows a record. So a question whose last edit does not read is active here,
//! and unreadable in that view. A session is taken whole: a subagent works for its
//! session, so what the session's own thread and its other subagents hold is active for it too, each by
//! the name of the agent that holds it.
//!
//! Active are the tasks in progress and in review, the open questions the session's agents are asked
//! and those they asked, and the intentions assigned to the session's own thread that have not ended
//! (D218, D219); then what the session waits on the person for (`waited_for`). A task in the backlog
//! or on hold is not: no one works on it now.
//!
//! Memories are left out for now, as [`ActiveWork`] says.

mod waited_for;

use super::{open_questions, question_facts, task_facts, Known, OpenQuestions};
use crate::intentions::IntentionParts;
use crate::model::{PlacementView, PrincipalKind, PrincipalView, RelationKind, RelationView, ScopeView, TaskStatus};
use crate::project_graph::{Followed, ProjectGraph, RecordViews};
use crate::rules::{self, ListedAs};
use crate::subject::{self, Agent, Session};
use crate::{intentions, ops};
use ankurah::property::PropertyAccessError;
use ankurah::EntityId;
use ankurah_commons::records::ClosedView;
use anyhow::Result;
use std::cmp::Reverse;
use std::collections::BTreeSet;

/// Whom what is active is read for: the caller, as far as it is known.
#[derive(Debug, Clone, Copy)]
pub enum ActiveFor<'a> {
    /// The agent this subject names (`subject`), of any harness, which stands on its whole session,
    /// also while no principal is bound to the agent itself.
    Agent(&'a str),
    /// This session, where which of its agents asks is not known.
    Session(&'a Session),
    /// One principal, of any project, for a command that carries no subject and acts as one: one bound
    /// to an agent of a session stands on that session, as the agent does, and any other, a person's
    /// among them, on itself alone.
    Principal(EntityId),
}

/// What is active: the tasks, the questions, the intentions and the decisions, by id. A memory attached
/// to the session is active too in principle, and is left out here, since a search finds no memory yet.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActiveWork {
    /// Each record once: those the caller holds, then those other agents of its session hold, then those
    /// it waits on the person for. Those held go principal by principal, the principals of the session's
    /// own thread first, then by project, by name and by id, each one's tasks first, then its questions
    /// and its intentions.
    pub records: Vec<ActiveRecord>,
    /// The ids of what could not be read or followed, so that a reader can say that something may be
    /// missing: a record's, or a relation's where which record it leads to is not known.
    pub unreadable: BTreeSet<EntityId>,
    /// Whether the caller stands on itself alone, as a person does, and on no session.
    pub alone: bool,
    /// The scopes the tasks held are worked in, in the order of [`ActiveScopes`], by the ids their relations
    /// hold. An id may be one its scope had before, or name none: [`scopes_worked_in`] follows them.
    worked_in: Vec<EntityId>,
}

/// An active record, and how it is active. One that is active in several ways is given by the nearest:
/// held by the caller before held by another agent, and either before waited for. Of several other
/// agents that hold it, the first in the order of [`ActiveWork::records`] is named.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveRecord {
    /// The id the record has now.
    pub id: EntityId,
    pub kind: ActiveKind,
    pub how: HowActive,
}

/// What an active record is. There is none for a memory, which [`read`] leaves out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActiveKind {
    Task,
    Question,
    Intention,
    Decision,
}

/// How a record is active for the caller.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum HowActive {
    /// The caller itself holds it, as any principal bound to it in any project.
    HeldByCaller,
    /// Another agent of the caller's session holds it; any agent does, where which one asks is not known.
    HeldByAgent { handle: String },
    /// The session waits on the person for it, and holds it not: an unfinished task of a person's that an
    /// active task depends on, or a proposed decision that one cites.
    WaitsOnThePerson,
}

/// What is active for `whose`, read through `graph`, any project's graph of the node, in every project.
/// None where no principal is known of the caller, retired or not, which is no error; a caller whose
/// principals are known and hold nothing, or have all retired, has work with no record. What a retired
/// principal holds is not active, since it acts for no agent.
///
/// A memory attached to the session is active too in principle and is left out, since a search finds no
/// memory yet.
///
/// A read that fails is an error. A value that does not read, or a record that cannot be followed, is
/// told by its id ([`ActiveWork::unreadable`]) and leaves the rest standing.
pub async fn read(graph: &ProjectGraph, whose: ActiveFor<'_>) -> Result<Option<ActiveWork>> {
    let known = Known::read(graph).await?;
    let agent = match whose {
        ActiveFor::Principal(id) => agent_of_session(&known, id)?,
        ActiveFor::Agent(_) | ActiveFor::Session(_) => None,
    };
    // A principal bound to an agent of a session stands on the session, as the agent does.
    let whose = agent.as_deref().map_or(whose, ActiveFor::Agent);
    let (mut at_work, mut is_known, mut is_a_person) = (Vec::new(), false, false);
    for (project, principals) in &known.projects {
        for p in subject::by_name(whose.principals_among(principals)) {
            is_known = true;
            // A retired principal acts for no agent.
            if p.active()? {
                is_a_person |= p.kind()? == PrincipalKind::Human;
                at_work.push((graph.graph_of_project(project), principals, p));
            }
        }
    }
    if !is_known {
        return Ok(None);
    }
    // A stable sort, so that those of one kind keep the order of the projects and the names.
    at_work.sort_by_key(|(_, _, p)| (!whose.is_caller(p), !is_own_thread(p)));
    let alone = matches!(whose, ActiveFor::Principal(_));
    let mut active = ActiveWork { records: Vec::new(), unreadable: BTreeSet::new(), alone, worked_in: Vec::new() };
    for (there, principals, p) in &at_work {
        let how = match whose.is_caller(p) {
            true => HowActive::HeldByCaller,
            false => HowActive::HeldByAgent { handle: p.handle()? },
        };
        active.add_tasks(there, p.id(), &how).await?;
        active.add_questions(there, p, principals, &how).await?;
        // A session's intentions are its own thread's; a principal of no session has its own.
        if alone || is_own_thread(p) {
            active.add_intentions(graph, p.id(), &how).await?;
        }
    }
    // A person waits on no person here.
    let kinds: &[RelationKind] = match is_a_person {
        true => &[RelationKind::WorkedIn],
        false => &[RelationKind::WorkedIn, RelationKind::DependsOn, RelationKind::Cites],
    };
    let held = active.held_tasks();
    let relations = graph.relations_of_kinds_from_any(&held.iter().copied().collect(), kinds).await?;
    for task in held {
        for scope in ops::scopes_in(task, &relations) {
            if !active.worked_in.contains(&scope) {
                active.worked_in.push(scope);
            }
        }
    }
    active.add_waited_for(graph, &known, &relations).await?;
    Ok(Some(active))
}

/// The subject of the agent of a session that the principal `id` is bound to; none for one bound to
/// none, as a person's is, and for an id that no principal of `known` has.
fn agent_of_session(known: &Known, id: EntityId) -> Result<Option<String>> {
    let subject = match principal_among(known, id) {
        Some(principal) => principal.subject()?,
        None => None,
    };
    Ok(subject.filter(|s| Agent::read(s).is_some()))
}

/// The principal `id` of any project of `known`.
fn principal_among(known: &Known, id: EntityId) -> Option<&PrincipalView> {
    known.projects.iter().flat_map(|(_, principals)| principals).find(|p| p.id() == id)
}

impl ActiveFor<'_> {
    /// Those of `principals`, one project's, whose work is active for the caller, retired ones among them.
    fn principals_among<'p>(&self, principals: &'p [PrincipalView]) -> Vec<&'p PrincipalView> {
        match self {
            ActiveFor::Agent(agent) => {
                Agent::read(agent).map(|agent| agent.session().principals(principals)).unwrap_or_default()
            }
            ActiveFor::Session(session) => session.principals(principals),
            ActiveFor::Principal(id) => principals.iter().filter(|p| p.id() == *id).collect(),
        }
    }

    /// Whether what `principal` holds is the caller's own, and not another agent's of its session.
    fn is_caller(&self, principal: &PrincipalView) -> bool {
        match self {
            ActiveFor::Agent(agent) => principal.subject().ok().flatten().as_deref() == Some(*agent),
            ActiveFor::Session(_) => false,
            ActiveFor::Principal(id) => principal.id() == *id,
        }
    }
}

/// Whether `principal` is bound to its session's own thread, not to a subagent.
fn is_own_thread(principal: &PrincipalView) -> bool {
    principal.subject().ok().flatten().and_then(|s| Agent::read(&s)).is_some_and(|agent| agent.is_own_thread())
}

impl ActiveWork {
    /// Adds the record `id`, unless it is among them already, by a nearer way or an earlier agent.
    fn add(&mut self, id: EntityId, kind: ActiveKind, how: &HowActive) {
        if self.records.iter().all(|r| r.id != id) {
            self.records.push(ActiveRecord { id, kind, how: how.clone() });
        }
    }

    /// Adds the tasks that `principal` works on now, as `fwd context` and the session view list them
    /// (`TaskStatus::listed_as`) and in their order.
    async fn add_tasks(&mut self, graph: &ProjectGraph, principal: EntityId, how: &HowActive) -> Result<()> {
        let mut tasks = Vec::new();
        for (task, parts) in graph.unfinished_tasks_assigned_to(principal).await? {
            match task_facts(&task, &parts, Ok(None)) {
                Ok(facts) if facts.status.listed_as() == Some(ListedAs::Active) => {
                    let in_review = facts.status == TaskStatus::InReview;
                    tasks.push((in_review, facts.priority.unwrap_or(i64::MAX), facts.created, task.id()));
                }
                Ok(_) => {}
                Err(_) => {
                    self.unreadable.insert(task.id());
                }
            }
        }
        tasks.sort();
        for (.., task) in tasks {
            self.add(task, ActiveKind::Task, how);
        }
        Ok(())
    }

    /// Adds the open questions that `p`, of `graph`'s project, whose `principals` are given, is asked, and then
    /// those it asked, each in the order a working set lists them. Neither the last edit of one nor whom it is
    /// between is read: no reader of an id needs them.
    async fn add_questions(
        &mut self,
        graph: &ProjectGraph,
        p: &PrincipalView,
        principals: &[PrincipalView],
        how: &HowActive,
    ) -> Result<()> {
        let OpenQuestions { asked_of, asked_by, unreadable } = open_questions(graph, p, principals).await?;
        self.unreadable.extend(unreadable);
        for questions in [asked_of, asked_by] {
            let mut open = Vec::new();
            for question in questions {
                let id = question.0.id();
                match question_facts(&question, None) {
                    Ok(facts) => open.push((facts.priority, Reverse(facts.created), id)),
                    Err(_) => {
                        self.unreadable.insert(id);
                    }
                }
            }
            open.sort();
            for (.., question) in open {
                self.add(question, ActiveKind::Question, how);
            }
        }
        Ok(())
    }

    /// Adds the intentions assigned to `principal`, less those fulfilled or withdrawn, which stay assigned
    /// until whoever holds them takes them off.
    async fn add_intentions(&mut self, graph: &ProjectGraph, principal: EntityId, how: &HowActive) -> Result<()> {
        let assignments = graph.relations_to(principal, Some(RelationKind::AssignedTo)).await?;
        for intention in ends_of_held(assignments.iter(), RelationView::from_id, &mut self.unreadable) {
            let read = followed::<(PlacementView, IntentionParts)>(graph, intention, &mut self.unreadable).await?;
            let Some((record, (placement, _))) = read else { continue };
            let closed = graph.component_of::<ClosedView>(&placement).await?;
            match intentions::outcome(closed.as_ref()) {
                Ok(None) => self.add(record, ActiveKind::Intention, how),
                Ok(Some(_)) => {}
                Err(_) => {
                    self.unreadable.insert(record);
                }
            }
        }
        Ok(())
    }

    /// The active tasks the caller or its session holds, in the order of the records.
    fn held_tasks(&self) -> Vec<EntityId> {
        let held = |r: &&ActiveRecord| r.kind == ActiveKind::Task && r.how != HowActive::WaitsOnThePerson;
        self.records.iter().filter(held).map(|r| r.id).collect()
    }
}

/// The scopes active tasks are worked in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveScopes {
    /// Each scope once, by the id it has now: those of the first task first, each task's in the order it
    /// came to be worked in them (`ops::worked_in`).
    pub scopes: Vec<EntityId>,
    /// The ids of those that could not be followed.
    pub unreadable: BTreeSet<EntityId>,
}

/// The scopes the active tasks that `active` says are held are worked in, where a command that finds no
/// scope of its own stands. Those of a task that is only waited for are not among them: the person works
/// there, and not the caller. They are followed apart from [`read`], so that a caller that has a scope pays
/// for no read of them.
///
/// A relation by which a task is worked in a scope, and that does not read, is passed over, as it is wherever
/// the scopes of a task are read (`ops::worked_in`).
pub async fn scopes_worked_in(graph: &ProjectGraph, active: &ActiveWork) -> Result<ActiveScopes> {
    let mut found = ActiveScopes { scopes: Vec::new(), unreadable: BTreeSet::new() };
    for id in &active.worked_in {
        if let Some((scope, _)) = followed::<ScopeView>(graph, *id, &mut found.unreadable).await? {
            if !found.scopes.contains(&scope) {
                found.scopes.push(scope);
            }
        }
    }
    Ok(found)
}

/// The end that `end` gives of each of `relations` that holds (`rules::holds`), in the order the relations were
/// made. One that does not read goes to `unreadable`, by its own id.
fn ends_of_held<'r>(
    relations: impl Iterator<Item = &'r RelationView>,
    end: impl Fn(&RelationView) -> Result<EntityId, PropertyAccessError>,
    unreadable: &mut BTreeSet<EntityId>,
) -> Vec<EntityId> {
    let mut held = Vec::new();
    for r in relations {
        let read = || -> Result<_, PropertyAccessError> {
            Ok(if rules::holds(r.kind()?, r.status()?) { Some((r.created()?, r.id(), end(r)?)) } else { None })
        };
        match read() {
            Ok(of_one_that_holds) => held.extend(of_one_that_holds),
            Err(_) => {
                unreadable.insert(r.id());
            }
        }
    }
    held.sort();
    held.into_iter().map(|(_, _, end)| end).collect()
}

/// The record `id` that a relation leads to, wherever in the node it is, with the id it has now. None for
/// one that the node does not hold as `R`, or that has a value that does not read, whose id goes to
/// `unreadable`.
async fn followed<R: RecordViews>(
    graph: &ProjectGraph,
    id: EntityId,
    unreadable: &mut BTreeSet<EntityId>,
) -> Result<Option<(EntityId, R)>> {
    match graph.follow::<R>(id).await {
        Ok(Followed::Held { record, found, .. }) => Ok(Some((record, found))),
        Err(failed) if failed.unread_value().is_none() => Err(failed.into()),
        Ok(Followed::NotHeld) | Err(_) => {
            unreadable.insert(id);
            Ok(None)
        }
    }
}
