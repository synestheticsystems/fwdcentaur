//! When a session last used each thing that its agents hold: the questions they asked or are asked, the tasks
//! assigned to them, the intentions assigned to its own thread, ended ones among them, and its memories, as
//! the person's view of the session has them (`session_view`). By those times and the session's active hours
//! each thing has an age, and has faded so far or not (`crate::fading`, which alone weighs them).
//!
//! An act is a use in the session of the agent that did it, and in every session that holds the thing where a
//! person did it. Three kinds are told apart as they are stored apart: work on the thing, here and for an
//! intention in `intentions`; a touch of a memory, which its attachments keep the time of; and a mention, in
//! `mentions`. A reply, a comment, a step and a mention that a migration made name a writer it guessed, and
//! are nobody's use. Nor is reading a thing, withdrawing it, or taking it off the session. A task keeps when
//! it last changed and not who changed it, so any change of one counts as the session's.
//!
//! Each kind of act is read for all the things it may be on together, `IDS_PER_READ` of them at a
//! time (`ProjectGraph::relations_to_any`, `ProjectGraph::messages_about_any`, `messages::replies_to_any`), and
//! never by a read for each thing. An edit, an ending and the mark of a migration are taken from the record
//! in hand (`ProjectGraph::component_of`), which asks the store nothing. The end of a relation, and the task of
//! a comment, by which a record was selected reads in each that a read gives.
//!
//! A read that fails fails the whole. A record that does not read makes what it is of not known, and what else
//! the session holds is known all the same, but for three: where an active hour of the session's does not read,
//! no age is known; where one leaves it open whether a text is an inventory, nothing that the text names is;
//! and a principal that does not say what kind it is fails the whole.

mod intentions;
mod mentions;

use crate::active_hours;
use crate::fading::{Age, Fading, HeldKind, LastUses, UseKind};
use crate::memories::{self, Attached};
use crate::messages::{self, Reply};
use crate::model::{
    MessageRoutingView, MigratedView, PlacementView, PrincipalKind, RelationKind, RelationView, TaskStatus,
};
use crate::project_graph::{ProjectGraph, ProjectGraphError};
use crate::rules::{self, ListedAs};
use crate::subject::Session;
use crate::working_set::{self, Extent, Holding, Known, SectionKind};
use ankurah::error::RetrievalError;
use ankurah::property::PropertyAccessError;
use ankurah::{EntityId, View};
use ankurah_commons::records::CreatedView;
use anyhow::Result;
use std::collections::{BTreeMap, BTreeSet};

/// A thing that the agents of a session hold, with when the session last used it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldThing {
    /// Its id; that of what ties it to the session where that does not say whose it is.
    pub id: EntityId,
    pub kind: HeldKind,
    /// What a reader names it by; none where it could not be read.
    pub title: Option<String>,
    /// None where it could not be read, or something that may be a use of it in the session.
    pub uses: Option<LastUses>,
    /// None where its uses are, or the session's active hours could not be read.
    pub age: Option<Age>,
}

impl HeldThing {
    pub fn fading(&self) -> Fading {
        Fading::of(self.kind, self.age)
    }
}

/// How many of `things` there are of each kind that have faded so far, those not known among them.
pub fn counts(things: &[HeldThing]) -> BTreeMap<(HeldKind, Fading), usize> {
    let mut counts = BTreeMap::new();
    for thing in things {
        *counts.entry((thing.kind, thing.fading())).or_default() += 1;
    }
    counts
}

/// What the agents of `session`, named by its key as it is now, hold in the projects `known` holds, each
/// thing once and in no order, with its last uses there and its age. What cannot be read is among it.
pub async fn read(graph: &ProjectGraph, known: &Known, session: &Session) -> Result<Vec<HeldThing>> {
    let users = Users::of(known, session)?;
    let held = working_set::read_session(graph, known, session, &extent()).await?;
    let mut found = Found::new();
    add_questions(graph, &users, &held.active, &mut found).await?;
    add_tasks(graph, &users, held.active.iter().chain(&held.left_on_hold), &mut found).await?;
    intentions::add(graph, &users, &held.active, &mut found).await?;
    add_memories(graph, &users, &mut found).await?;
    mentions::add(graph, &users, &mut found).await?;

    let uses: BTreeMap<EntityId, LastUses> =
        found.iter().filter_map(|(id, thing)| Some((*id, thing.uses()?))).collect();
    let hours = match uses.values().map(LastUses::latest_work_or_touch).min() {
        Some(oldest) => match active_hours::of_session(graph, session, oldest).await {
            Ok(hours) => Some(hours),
            // An hour that does not read may have begun after any of the uses, and which ages it would leave
            // too low is not known, so none is given.
            Err(ProjectGraphError::Property(_)) => None,
            Err(failed) => return Err(failed.into()),
        },
        None => None,
    };
    let things = found.into_iter().map(|(id, Thing { kind, title, .. })| {
        let uses = uses.get(&id).copied();
        let age = uses.zip(hours.as_ref()).map(|(uses, hours)| Age::of(kind, &uses, hours));
        HeldThing { id, kind, title, uses, age }
    });
    Ok(things.collect())
}

/// What a working set is read for here: the questions and the tasks assigned.
fn extent() -> Extent {
    Extent {
        sections: vec![SectionKind::AskedOfYou, SectionKind::YouAsked, SectionKind::Assigned],
        ready_in: None,
        ready: 0,
        unread: 0,
        hold_reasons: false,
    }
}

/// Whose acts are uses in a session: its agents', active or retired, and every person's.
struct Users {
    agents: BTreeSet<EntityId>,
    people: BTreeSet<EntityId>,
}

/// An act that is a use in the session, or may be one.
#[derive(Debug, Clone, Copy)]
enum Use {
    /// When it was done, in milliseconds since the epoch.
    At(i64),
    /// Something that decides whether it is one, or when it was done, does not read: who did it or when,
    /// whether what ties it to the thing stands, whether the text that names the thing is an inventory, or
    /// whether a comment is the one that says the thing was withdrawn.
    NotRead,
}

impl Users {
    fn of(known: &Known, session: &Session) -> Result<Users> {
        let (mut agents, mut people) = (BTreeSet::new(), BTreeSet::new());
        for (_, principals) in &known.projects {
            agents.extend(session.principals(principals).iter().map(|p| p.id()));
            for p in principals {
                if p.kind()? == PrincipalKind::Human {
                    people.insert(p.id());
                }
            }
        }
        Ok(Users { agents, people })
    }

    /// What an act by `by` at `at`, each none where it does not read, is to the session; none where somebody
    /// else did it.
    fn use_by(&self, by: Option<EntityId>, at: Option<i64>) -> Option<Use> {
        self.may_use(by).then(|| by.and(at).map_or(Use::NotRead, Use::At))
    }

    /// Whether an act by `by` is a use, or may be one, where who did it does not read.
    fn may_use(&self, by: Option<EntityId>) -> bool {
        by.is_none_or(|by| self.agents.contains(&by) || self.people.contains(&by))
    }
}

/// The id in a reference that a record holds; none where the record does not give the reference, or the
/// reference no id.
fn id_read<E>(held: Result<Result<EntityId, E>, PropertyAccessError>) -> Option<EntityId> {
    held.ok()?.ok()
}

/// Whether the relation `r`, which is of `kind`, stands; none where its status does not read, so that it may.
fn stands(r: &RelationView, kind: RelationKind) -> Option<bool> {
    r.status().ok().map(|status| rules::holds(kind, status))
}

/// Whether a migration made `record`, which names a writer that it guessed, so that nobody used anything by it.
async fn of_a_migration(graph: &ProjectGraph, record: &impl View) -> Result<bool, RetrievalError> {
    Ok(graph.component_of::<MigratedView>(record).await?.is_some())
}

/// What has been read of one thing and its uses so far.
struct Thing {
    kind: HeldKind,
    title: Option<String>,
    work: Option<i64>,
    touch: Option<i64>,
    mention: Option<i64>,
    not_read: bool,
}

/// What a session holds, by id.
type Found = BTreeMap<EntityId, Thing>;

impl Thing {
    fn read(kind: HeldKind, title: String) -> Thing {
        Thing { kind, title: Some(title), work: None, touch: None, mention: None, not_read: false }
    }

    fn not_read(kind: HeldKind) -> Thing {
        Thing { kind, title: None, work: None, touch: None, mention: None, not_read: true }
    }

    /// Adds a use of it, where `made` is one: the last of each kind stays.
    fn add(&mut self, kind: UseKind, made: Option<Use>) {
        let last = match kind {
            UseKind::Work => &mut self.work,
            UseKind::Touch => &mut self.touch,
            UseKind::Mention => &mut self.mention,
        };
        match made {
            Some(Use::At(at)) => *last = (*last).max(Some(at)),
            Some(Use::NotRead) => self.not_read = true,
            None => {}
        }
    }

    /// Its last uses, where everything that may be one was read.
    fn uses(&self) -> Option<LastUses> {
        let work = self.work.filter(|_| !self.not_read)?;
        Some(LastUses { work, touch: self.touch, mention: self.mention })
    }
}

/// The questions that `holdings`' principals asked or are asked. Work on one is its asking, by which it came
/// to the session whoever asked it, an edit of its text, and a reply in its thread.
async fn add_questions(graph: &ProjectGraph, users: &Users, holdings: &[Holding], found: &mut Found) -> Result<()> {
    let mut questions = BTreeSet::new();
    for holding in holdings {
        let asked_of = holding.asked_of().map(|(question, _)| question);
        for question in asked_of.chain(holding.asked_by().map(|(question, _)| question)) {
            questions.insert(question.id);
            let mut thing = Thing::read(HeldKind::Question, question.title.clone());
            thing.add(UseKind::Work, Some(question.created.map_or(Use::NotRead, Use::At)));
            // An edit that names nobody is nobody's use: no editor is guessed.
            if let Some(editor) = question.edited_by {
                thing.add(UseKind::Work, users.use_by(Some(editor), question.changed));
            }
            found.insert(question.id, thing);
        }
        for id in not_read_in(holding, &[SectionKind::AskedOfYou, SectionKind::YouAsked]) {
            found.insert(id, Thing::not_read(HeldKind::Question));
        }
    }
    for Reply { to, by, at, of_a_migration } in messages::replies_to_any(graph, &questions).await? {
        for question in to.iter().filter(|_| !of_a_migration) {
            if let Some(thing) = found.get_mut(question) {
                thing.add(UseKind::Work, users.use_by(by, at));
            }
        }
    }
    Ok(())
}

/// The tasks assigned to `holdings`' principals. Work on one is any change of it, since it keeps when it last
/// changed and not who changed it, its assignment among them; a comment on it; and the adding, the checking
/// and the taking off of a step.
async fn add_tasks<'a>(
    graph: &ProjectGraph,
    users: &Users,
    holdings: impl Iterator<Item = &'a Holding>,
    found: &mut Found,
) -> Result<()> {
    let mut tasks = BTreeSet::new();
    for holding in holdings {
        for (task, status) in holding.assigned() {
            tasks.insert(task.id);
            let mut thing = Thing::read(kind_of_task(status), task.title.clone());
            thing.add(UseKind::Work, Some(task.changed.map_or(Use::NotRead, Use::At)));
            found.insert(task.id, thing);
        }
        // One that does not read may be one that is worked on.
        for id in not_read_in(holding, &[SectionKind::Assigned]) {
            found.insert(id, Thing::not_read(HeldKind::ActiveTask));
        }
    }
    // As the read of the replies to the questions, this names a property that a message may lack, and fails on
    // a store too large to read whole in which no message at all has it.
    type OnTask = (PlacementView, (CreatedView, MessageRoutingView));
    for (placement, (written, routing)) in graph.messages_about_any::<OnTask>("task", &tasks).await? {
        let Some(task) = routing.task()?.and_then(|task| task.id().ok()) else { continue };
        if of_a_migration(graph, &placement).await? {
            continue;
        }
        let at = messages::written_at(&written).ok();
        if let Some(thing) = found.get_mut(&task) {
            thing.add(UseKind::Work, users.use_by(id_read(written.by().map(|by| by.id())), at));
        }
    }
    for step in graph.relations_to_any(&tasks, RelationKind::StepOf).await? {
        let Some(thing) = found.get_mut(&step.to_id()?) else { continue };
        if of_a_migration(graph, &step).await? {
            continue;
        }
        thing.add(UseKind::Work, users.use_by(id_read(step.created_by().map(|by| by.id())), step.created().ok()));
        match (step.closed_by(), step.closed()) {
            (Ok(None), _) | (_, Ok(None)) => {}
            (by, at) => {
                let by = by.ok().flatten().and_then(|by| by.id().ok());
                thing.add(UseKind::Work, users.use_by(by, at.ok().flatten()));
            }
        }
    }
    Ok(())
}

/// The lines a task with `status` goes by: those of one that is worked on, or of one that waits.
fn kind_of_task(status: TaskStatus) -> HeldKind {
    match status.listed_as() {
        Some(ListedAs::Active) => HeldKind::ActiveTask,
        // A finished task is among none that a session holds.
        Some(ListedAs::Backlog | ListedAs::OnHold) | None => HeldKind::WaitingTask,
    }
}

/// The ids of what the sections `kinds` of `holding` could not read.
fn not_read_in<'a>(holding: &'a Holding, kinds: &'a [SectionKind]) -> impl Iterator<Item = EntityId> + 'a {
    let sections = holding.sections.iter().filter(|section| kinds.contains(&section.kind));
    sections.flat_map(|section| section.unreadable.iter().copied())
}

/// The open memories attached to the session's agents. Work on one is its attachment, which an agent makes
/// for itself alone; where several stand, the last made counts, and the last touch that any of them keeps.
async fn add_memories(graph: &ProjectGraph, users: &Users, found: &mut Found) -> Result<()> {
    // A memory whose title does not read, or the times of one of its attachments, is not among those listed.
    let read = memories::attached_to_any(graph, &users.agents).await?;
    for Attached { memory: (placement, (_, title, ..)), to, .. } in &read.listed {
        let mut thing = Thing::read(HeldKind::Memory, title.title()?);
        for attachment in to {
            thing.add(UseKind::Work, Some(Use::At(attachment.created()?)));
            thing.add(UseKind::Touch, attachment.last_used()?.map(Use::At));
        }
        found.insert(placement.id(), thing);
    }
    found.extend(read.unreadable.into_keys().map(|id| (id, Thing::not_read(HeldKind::Memory))));
    Ok(())
}
