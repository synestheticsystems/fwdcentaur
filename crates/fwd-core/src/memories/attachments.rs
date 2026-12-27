//! What attaches a memory to a session: an accepted `attached_to` relation from the memory to a
//! principal of one of its agents. Detaching retracts it with who, when and why on the relation
//! itself, and it stays, so that whoever finds the memory later is told where it was learned and why
//! it was let go. The memory stays too, open.

use super::several::{each_once, in_each_project, Act};
use super::{outcome_once_read, refuse_ended, relation_to_maker, Actor, MemoriesRead, PlacedMemory};
use crate::model::{RelationKind, RelationStatus, RelationView};
use crate::now_ms;
use crate::ops;
use crate::project_graph::{Followed, ProjectGraph, ProjectGraphError, ProjectTransaction, Whose};
use crate::rules::{self, short_id};
use ankurah::component::Mutable;
use ankurah::property::{PropertyAccessError, Ref};
use ankurah::EntityId;
use ankurah_commons::records::ClosedView;
use anyhow::{bail, Result};
use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap};

/// An open memory attached to some of the principals it was read for.
#[derive(Debug)]
pub struct Attached {
    pub memory: PlacedMemory,
    /// Its project, as a reader of the graph it was read through names it.
    pub project: Whose,
    /// The attachments that stand to those principals, the first made first: whom it is attached to
    /// and since when.
    pub to: Vec<RelationView>,
}

/// The open memories attached to any of `principals`, of any project, each once, by when it came to
/// them, the newest first: where it is attached to several of them, by the first of the attachments
/// that stand, and of two that came at the same moment the lesser id first. The attachments are read
/// at once, however many the principals are. A memory is among those that could not be read, and not
/// listed, where one of its attachments, its record, or its ending cannot be; a read that failed fails
/// this one.
pub async fn attached_to_any(graph: &ProjectGraph, principals: &BTreeSet<EntityId>) -> Result<MemoriesRead<Attached>> {
    let mut unreadable = BTreeSet::new();
    let mut standing: HashMap<EntityId, Vec<(i64, RelationView)>> = HashMap::new();
    for r in graph.relations_to_any(principals, RelationKind::AttachedTo).await? {
        let Ok(memory) = r.from_id() else {
            unreadable.insert(r.id());
            continue;
        };
        match stands_since(&r) {
            Ok(Some(since)) => standing.entry(memory).or_default().push((since, r)),
            Ok(None) => {}
            Err(_) => {
                unreadable.insert(memory);
            }
        }
    }
    standing.retain(|memory, _| !unreadable.contains(memory));
    let mut came = Vec::new();
    for (id, mut to) in standing {
        to.sort_by_key(|(since, r)| (*since, r.id()));
        let Some((memory, project)) = followed(graph, id).await? else {
            unreadable.insert(id);
            continue;
        };
        let closed = graph.component_of::<ClosedView>(&memory.0).await?;
        match outcome_once_read(&memory, closed.as_ref()) {
            Ok(None) => {
                let first = to.first().map(|(since, _)| *since);
                let to = to.into_iter().map(|(_, r)| r).collect();
                came.push(((Reverse(first), id), Attached { memory, project, to }));
            }
            Ok(Some(_)) => {}
            Err(_) => {
                unreadable.insert(id);
            }
        }
    }
    came.sort_by_key(|(key, _)| *key);
    Ok(MemoriesRead { listed: came.into_iter().map(|(_, attached)| attached).collect(), unreadable })
}

/// The memory `id`, which an attachment names, wherever it is, with its project; none where the node
/// holds none whole by that id, or cannot tell which project it is in. A read that failed is an error.
async fn followed(graph: &ProjectGraph, id: EntityId) -> Result<Option<(PlacedMemory, Whose)>, ProjectGraphError> {
    match graph.follow::<PlacedMemory>(id).await {
        Ok(Followed::Held { project, found, .. }) => Ok(Some((found, project))),
        Ok(Followed::NotHeld) | Err(ProjectGraphError::Property(_)) => Ok(None),
        Err(failed) => Err(failed),
    }
}

/// When the attachment `r` was made, where it stands.
fn stands_since(r: &RelationView) -> Result<Option<i64>, PropertyAccessError> {
    if !rules::holds(RelationKind::AttachedTo, r.status()?) {
        return Ok(None);
    }
    Ok(Some(r.created()?))
}

/// Attaches the memory to the actor, as the principal it acts as: the attachment that stands to any
/// of the actor's principals, where one does, so that attaching twice keeps one; else a new one,
/// beside those that ended. It lives with the memory, in its project. An agent attaches one to
/// itself alone.
pub async fn attach(graph: &ProjectGraph, actor: &Actor, (placement, _): &PlacedMemory) -> Result<RelationView> {
    actor.refuse_person(
        "a memory is attached to an agent's session, and a person's command is of none, so a person attaches none yet",
    )?;
    refuse_ended(graph, placement, "not attached").await?;
    if let Some(standing) = attachments(graph, placement.id(), actor.principals()).await?.into_iter().next() {
        return Ok(standing);
    }
    let trx = graph.graph_of(placement)?.begin();
    // Read through the transaction, the view follows the relation once it is committed.
    let made =
        trx.create(&relation_to_maker(&trx, actor.me, RelationKind::AttachedTo, placement.id())).await?.read()?;
    trx.commit().await?;
    Ok(made)
}

/// The attachments of the memory `memory` to any of `principals` that stand, the first made first.
pub(super) async fn attachments(
    graph: &ProjectGraph,
    memory: EntityId,
    principals: &BTreeSet<EntityId>,
) -> Result<Vec<RelationView>> {
    let mut standing = Vec::new();
    for r in graph.relations_from(memory, Some(RelationKind::AttachedTo)).await? {
        if let (Some(since), true) = (stands_since(&r)?, principals.contains(&r.to_id()?)) {
            standing.push((since, r));
        }
    }
    standing.sort_by_key(|(since, r)| (*since, r.id()));
    Ok(standing.into_iter().map(|(_, r)| r).collect())
}

/// A memory detached, and the principals it was attached to until then, each once.
#[derive(Debug, PartialEq, Eq)]
pub struct Detached {
    pub memory: EntityId,
    pub from: Vec<EntityId>,
}

/// Detaches each of `memories`, for `reason`: every attachment of it that stands is ended with who,
/// when and why on it, off the whole session where the session's own thread does it, off itself
/// alone where a subagent does ([`Actor::lets_go_for`]), and off those `from` names where a person
/// does, who has to name them, as an agent may not. All of them or none, within a project
/// ([`in_each_project`]): one that is attached to none of those is refused before anything is
/// written, with every other that is.
pub async fn detach(
    graph: &ProjectGraph,
    actor: &Actor,
    memories: &[PlacedMemory],
    from: &[EntityId],
    reason: &str,
) -> Result<Vec<Detached>> {
    let reason = reason.trim();
    if reason.is_empty() {
        bail!("a memory is detached with a reason, which whoever finds it later reads: --reason cannot be blank");
    }
    let named: BTreeSet<EntityId> = from.iter().copied().collect();
    let off = match (actor.is_person(), named.is_empty()) {
        (true, true) => bail!("refused: nothing is attached to a person, so name whom to detach it from with --from"),
        (true, false) => &named,
        (false, true) => actor.lets_go_for(),
        (false, false) => bail!(
            "refused: an agent detaches a memory from its own session alone, since whether another keeps it is for that one or a person to decide; leave out --from"
        ),
    };
    let (mut ending, mut held_by_none) = (Vec::new(), Vec::new());
    for memory in each_once(memories) {
        let standing = attachments(graph, memory.0.id(), off).await?;
        if standing.is_empty() {
            held_by_none.push(short_id(&memory.0.id()));
        }
        ending.push((memory, standing));
    }
    if !held_by_none.is_empty() {
        let whom = match (actor.is_person(), off == actor.principals()) {
            (true, _) => "anyone --from names",
            (false, true) => "you",
            (false, false) => "your session",
        };
        bail!("refused, and nothing was detached: not attached to {whom}: {}", ops::and_list(&held_by_none));
    }
    let at = now_ms();
    let ending =
        ending.into_iter().map(|(memory, attachments)| (memory, Ending { attachments, by: actor.me, at, reason }));
    in_each_project(graph, ending.collect(), "detached").await
}

/// The end of the attachments `attachments` of one memory, by `by` at `at`, for `reason`.
struct Ending<'a> {
    attachments: Vec<RelationView>,
    by: EntityId,
    at: i64,
    reason: &'a str,
}

impl Act for Ending<'_> {
    type Written = Detached;

    async fn write(self, trx: &ProjectTransaction, (placement, _): &PlacedMemory) -> Result<Detached> {
        let mut from = Vec::with_capacity(self.attachments.len());
        for r in &self.attachments {
            let m = trx.edit(r)?;
            m.status()?.set(&RelationStatus::Retracted)?;
            m.closed_by()?.set(&Some(Ref::new(self.by)))?;
            m.closed()?.set(&Some(self.at))?;
            m.closed_reason()?.set(&Some(self.reason.to_string()))?;
            let principal = r.to_id()?;
            if !from.contains(&principal) {
                from.push(principal);
            }
        }
        Ok(Detached { memory: placement.id(), from })
    }
}
