//! Memories: what an agent learned that a later reader should know or act on, kept so that no one
//! has to learn it again. Each is one entity: fwd's `Memory`, which says that it is one, with the
//! Commons' `Title`, the sentence every list shows, `Reason`, why it is worth keeping, `Description`,
//! what the sentence cannot carry, and `Created`, then `Edited` once reworded and `Closed` once it
//! ended, placed in a project by fwd's `Placement` (`project_graph`). A read hands out the views of
//! the components every memory carries with its placement, [`PlacedMemory`], and the other two are
//! read through `ProjectGraph::component_of`: a read that named them would leave out every memory
//! that has none.
//!
//! A memory is attached to the session whose agent wrote it down, and may be attached to others. fwd
//! holds no record of a session, so it is attached to principals of the session's agents, by an
//! `attached_to` relation for each, which lives with the memory in its project (`attachments`). What
//! a session has attached is what any of its principals has (`actor`). An agent is given its own as its
//! context starts over, with how many others its session has (`at_a_start`). A memory that is attached to
//! someone else, or was, says so to whoever finds it (`standing`), so that no one takes it to hold
//! more broadly than where it was learned. What is done to several memories at once is done to all of
//! a project's or to none (`several`). An attachment that does not read has the lists that read it count
//! the memory as one that could not be read; that, or a touch that does not read, keeps the memory from
//! being shown; and neither stops an act on it by anyone it is not to (`unread`).
//!
//! That a memory bore on an agent's work is said by a touch, a `touched_by` relation of its own, which
//! says when, in which scope and on what (`touches`).
//!
//! Nothing here acts by how old a memory is or by how long nobody used it.

mod actor;
mod at_a_start;
mod attachments;
mod several;
mod standing;
mod touches;
mod unread;

pub use actor::{Actor, Attachees};
pub use at_a_start::{at_a_start, AtAStart};
pub use attachments::{attach, attached_to_any, detach, Attached, Detached};
use attachments::{followed, stands_to};
pub use standing::{of_project, standing, Standing};
pub(crate) use touches::touch_named;
pub use touches::{bears_on, touch, touches, NotWork, Occasion, Touch, BEARS_ON_KEY};
use unread::count;
pub use unread::{RelationNotRead, Unreadable};

use crate::lifecycle;
use crate::model::{
    Memory, MemoryView, Placement, PlacementView, Relation, RelationKind, RelationStatus, RelationView,
};
use crate::project_graph::{ProjectGraph, ProjectTransaction};
use crate::references::{self, Written};
use crate::rules::short_id;
use crate::session_view::one_line;
use crate::{now_ms, ops};
use ankurah::component::Mutable;
use ankurah::property::{PropertyAccessError, PropertyError};
use ankurah::EntityId;
use ankurah_commons::records::{
    ClosedView, CreatedView, Description, DescriptionView, Reason, ReasonView, Title, TitleView,
};
use anyhow::{bail, Result};
use serde_json::json;
use std::collections::BTreeMap;

/// The components every memory carries beside its placement, which a read takes it by: `Memory` tells
/// it from the other kinds of record a placement is on.
pub type MemoryParts = (MemoryView, TitleView, ReasonView, DescriptionView, CreatedView);

/// A memory as every read hands it out: its placement, whose id is the memory's, and [`MemoryParts`].
pub type PlacedMemory = (PlacementView, MemoryParts);

/// How many characters a memory's title has at most: a sentence, which every list shows whole.
pub const TITLE_LIMIT: usize = 200;

/// The most open memories attached to one session, its own thread's and its subagents' together, that
/// its agents are not asked to go through. What an agent reads at its start is kept short by letting go
/// what no longer bears on the work, and not by a cut.
pub const ATTACHED_TO_SESSION_THRESHOLD: usize = 12;

/// How a memory ended, as its `Closed.outcome` says. It has no status of its own: it is open until
/// it carries `Closed` with a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, strum::Display, strum::EnumString, strum::IntoStaticStr)]
#[strum(serialize_all = "snake_case")]
pub enum Outcome {
    Superseded,
    Withdrawn,
}

/// How the memory whose `Closed` is `closed` ended; none while it is open. One that ended with a
/// word that is neither outcome cannot be read, and is never taken for an open one.
pub fn outcome(closed: Option<&ClosedView>) -> Result<Option<Outcome>, PropertyAccessError> {
    let Some(closed) = closed else { return Ok(None) };
    if closed.closed()?.is_none() {
        return Ok(None);
    }
    let word = closed.outcome()?.unwrap_or_default();
    match word.parse() {
        Ok(outcome) => Ok(Some(outcome)),
        Err(_) => Err(PropertyError::InvalidValue { value: word, ty: "a memory's outcome".into() }.into()),
    }
}

/// How the memory, whose `Closed` is `closed`, ended ([`outcome`]), once each value that a list gives
/// of it and of its end reads, so that no list fails on one memory after it was counted among those that
/// read. An empty text reads as missing, so each text reads through [`ops::text`].
fn outcome_once_read(
    (_, (_, title, why, description, created)): &PlacedMemory,
    closed: Option<&ClosedView>,
) -> Result<Option<Outcome>, PropertyAccessError> {
    title.title()?;
    ops::text(why.reason())?;
    ops::text(description.description())?;
    created.created()?;
    created.by()?.id().map_err(PropertyError::from)?;
    let ended = outcome(closed)?;
    if let (Some(_), Some(closed)) = (ended, closed) {
        closed.reason()?;
        closed.by()?.map(|by| by.id()).transpose().map_err(PropertyError::from)?;
    }
    Ok(ended)
}

/// Memories read together: those that could be read, in the order the read gives them, and those that
/// could not, which a reader is told of rather than shown fewer without a word.
#[derive(Debug)]
pub struct MemoriesRead<T> {
    pub listed: Vec<T>,
    pub unreadable: Unreadable,
}

/// What a memory is made of, as its writer gives it.
#[derive(Debug, Clone, Copy)]
pub struct NewMemory<'a> {
    pub title: &'a str,
    pub why: &'a str,
    /// Blank where the title carries everything.
    pub description: &'a str,
}

/// A memory [`create`] made.
#[derive(Debug)]
pub struct Made {
    pub memory: PlacedMemory,
    /// The memories of the project that could not be read, so that whether one of them says the same and is
    /// still open is not known.
    pub not_compared: Unreadable,
    /// How many are attached to the writer's session with this one, of those that can be read; none for a
    /// writer no session is known for.
    pub of_session: Option<usize>,
}

/// Writes down a memory in the graph's project, attached to the principal `actor` acts as, in one
/// transaction, so that none is ever made attached to no one. One whose title an open memory of the
/// project has already, but for case and spacing, is refused naming that one, whomever it is attached
/// to, so that a command run twice makes one memory, and so do two agents that learned the same; the
/// refusal offers to attach it where it is not attached to the actor already. A memory that cannot be
/// compared stops no other from being written down, and is said instead ([`Made::not_compared`]).
pub async fn create(graph: &ProjectGraph, actor: &Actor, new: NewMemory<'_>) -> Result<Made> {
    actor.refuse_person("a memory is attached to the session of the agent that writes it down, and a person's command is of none, so a person writes none down yet")?;
    let title = checked_title(new.title)?;
    let why = new.why.trim().to_string();
    if why.is_empty() {
        bail!("a memory says why it is worth keeping and what it rests on: --why cannot be blank");
    }
    let not_compared = match titled_alike(graph, &title).await? {
        Alike::Stands { memory, attachments } => {
            let same = short_id(&memory);
            let mut is_the_writers = false;
            for r in &attachments {
                is_the_writers |= stands_to(r, actor.principals()).map_err(|unread| RelationNotRead::new(r, unread))?;
            }
            if is_the_writers {
                bail!("refused: the memory {same} says the same and is attached to you already; `fwd memory show {same}` shows it")
            }
            bail!("refused: the memory {same} of this project says the same; `fwd memory show {same}` shows it, and `fwd memory attach {same}` attaches it to you")
        }
        Alike::NoneRead { not_compared } => not_compared,
    };
    // Read before the memory is made, so that a read that fails is not taken for one that was not made.
    let of_session = match actor.session() {
        Some(session) => Some(attached_to_any(graph, session).await?.listed.len() + 1),
        None => None,
    };
    let trx = graph.begin();
    let (placement, memory, title, why, description, created) = trx
        .create(&(
            Placement { project: trx.project() },
            Memory {},
            Title { title },
            Reason { reason: why },
            Description { description: new.description.trim().to_string() },
            lifecycle::created(actor.me, now_ms()),
        ))
        .await?;
    // Read through the transaction, the views follow the record once it is committed.
    let parts = (memory.read()?, title.read()?, why.read()?, description.read()?, created.read()?);
    let memory = (placement.read()?, parts);
    trx.create(&relation_to_maker(&trx, actor.me, RelationKind::AttachedTo, placement.id())).await?;
    trx.commit().await?;
    Ok(Made { memory, not_compared, of_session })
}

/// `title` as a memory keeps it, on one line; refused where it is blank, is longer than
/// [`TITLE_LIMIT`], or names a record in double brackets, which a list would print as an id or, once
/// named, as a sentence of another length.
fn checked_title(title: &str) -> Result<String> {
    let title = one_line(title);
    if title.is_empty() {
        bail!("a memory's title is one sentence that stands alone, and cannot be blank");
    }
    let length = title.chars().count();
    if length > TITLE_LIMIT {
        bail!(
            "a memory's title is one sentence of at most {TITLE_LIMIT} characters, and this one has {length}: give what it cannot carry with --description"
        );
    }
    if let Some(named) = references::find(&title).into_iter().find(|f| matches!(f.written, Written::Bracketed(_))) {
        bail!(
            "a memory's title names no record in brackets, since every list shows the title as it is: put `{}` in --description",
            named.written.as_typed()
        );
    }
    Ok(title)
}

/// Whether a memory of a project says what a new one would.
enum Alike {
    /// This one does, and is open; with every attachment of it there was, whatever became of each.
    Stands { memory: EntityId, attachments: Vec<RelationView> },
    /// None that could be read does; of these it could not be.
    NoneRead { not_compared: Unreadable },
}

/// Whether an open memory of the graph's project is titled `title` but for case and spacing. A project's
/// memories are found by the attachments made in it, whatever became of them, since each memory is made
/// with one (`ProjectGraph::relations_of_kind`), and each is then read by its id and compared here: a read
/// that selected by what only a memory carries would load every record of a store that holds none.
async fn titled_alike(graph: &ProjectGraph, title: &str) -> Result<Alike> {
    let wanted = title.to_lowercase();
    let mut not_compared = Unreadable::new();
    let mut memories: BTreeMap<EntityId, Vec<RelationView>> = BTreeMap::new();
    for r in graph.relations_of_kind(RelationKind::AttachedTo).await? {
        match r.from_id() {
            Ok(memory) => memories.entry(memory).or_default().push(r),
            Err(unread) => count(&mut not_compared, RelationNotRead::new(&r, unread)),
        }
    }
    for (id, attachments) in memories {
        // One that is not whole no one could attach in place of the new one.
        let Some((memory, _)) = followed(graph, id).await? else {
            not_compared.insert(id, None);
            continue;
        };
        let (placement, (_, said, ..)) = &memory;
        let alike = said.title().map(|said| one_line(&said).to_lowercase() == wanted);
        if !graph.owns(placement) || matches!(alike, Ok(false)) {
            continue;
        }
        let closed = graph.component_of::<ClosedView>(placement).await?;
        match outcome_once_read(&memory, closed.as_ref()) {
            Ok(None) => return Ok(Alike::Stands { memory: id, attachments }),
            Ok(Some(_)) => {}
            Err(_) => {
                not_compared.insert(id, None);
            }
        }
    }
    Ok(Alike::NoneRead { not_compared })
}

/// Refuses an act on a memory that has ended, in the words `refused` ends with.
async fn refuse_ended(graph: &ProjectGraph, placement: &PlacementView, refused: &str) -> Result<()> {
    match outcome(graph.component_of::<ClosedView>(placement).await?.as_ref())? {
        Some(ended) => bail!("refused: {} was {ended}, and one that has ended is {refused}", short_id(&placement.id())),
        None => Ok(()),
    }
}

/// An accepted relation of `kind` from the memory `memory` to the principal `maker`, who makes it, in
/// the project of `trx`: what attaches a memory, and what a touch of one is, since an agent does
/// either for itself alone.
fn relation_to_maker(trx: &ProjectTransaction, maker: EntityId, kind: RelationKind, memory: EntityId) -> Relation {
    let via = json!({"actor_id": maker.to_base64()});
    ops::new_relation(trx.project(), maker, kind, (memory, maker), RelationStatus::Accepted, via, None, None)
}
