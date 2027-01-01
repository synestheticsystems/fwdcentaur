//! Where a memory stands: whether it ended, whom it is attached to and whom it was detached from,
//! with when, by whom and why. It is what a reader who finds a memory that is not attached to them is
//! told before the memory itself.

use super::attachments::{made_once_read, stands};
use super::unread::count;
use super::{outcome_once_read, MemoriesRead, Outcome, PlacedMemory, RelationNotRead, Unreadable};
use crate::model::{MemoryView, PlacementView, RelationKind, RelationView};
use crate::project_graph::ProjectGraph;
use ankurah::EntityId;
use ankurah_commons::records::ClosedView;
use anyhow::Result;
use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap};

/// Where a memory stands, each of its values read once as it was made.
#[derive(Debug)]
pub struct Standing {
    /// How it ended, with the `Closed` that says when, by whom and why; none while it is open.
    pub ended: Option<(Outcome, ClosedView)>,
    /// The attachments that stand, the first made first.
    pub attached: Vec<RelationView>,
    /// The attachments that ended, the first ended first.
    pub detached: Vec<RelationView>,
}

impl Standing {
    /// Where a memory stands that `ended` so, by every attachment there has been of it.
    fn of(ended: Option<(Outcome, ClosedView)>, attachments: Vec<RelationView>) -> Result<Standing, RelationNotRead> {
        let (mut attached, mut detached) = (Vec::new(), Vec::new());
        let read = |r: &RelationView| Ok((stands(r)?, r.closed()?, made_once_read(r)?));
        for r in attachments {
            match read(&r).map_err(|unread| RelationNotRead::new(&r, unread))? {
                (true, _, made) => attached.push((made, r)),
                (false, ended, made) => detached.push(((ended, made), r)),
            }
        }
        attached.sort_by_key(|(since, r)| (*since, r.id()));
        detached.sort_by_key(|(when, r)| (*when, r.id()));
        Ok(Standing {
            ended,
            attached: attached.into_iter().map(|(_, r)| r).collect(),
            detached: detached.into_iter().map(|(_, r)| r).collect(),
        })
    }
}

/// Where the memory `memory` stands, whichever project it is in. An attachment that does not read, to
/// whomever it is, refuses it ([`RelationNotRead`]).
pub async fn standing(graph: &ProjectGraph, memory: &PlacedMemory) -> Result<Standing> {
    let closed = graph.component_of::<ClosedView>(&memory.0).await?;
    let ended = outcome_once_read(memory, closed.as_ref())?.zip(closed);
    let attachments = graph.relations_from(memory.0.id(), Some(RelationKind::AttachedTo)).await?;
    Ok(Standing::of(ended, attachments)?)
}

/// Every memory of the graph's project with where it stands, by when it was written down, the newest
/// first, and of two written down at the same moment the lesser id first. The attachments, which live
/// with the memories in the project, and the memories are each read in parts, so that no read fails for
/// how many the project holds ([`ProjectGraph::all_in_parts`]). One that lacks a part every memory has,
/// attached or not, is among those that could not be read, and so is what an attachment names and no read
/// found.
pub async fn of_project(graph: &ProjectGraph) -> Result<MemoriesRead<(PlacedMemory, Standing)>> {
    let mut unreadable = Unreadable::new();
    let mut attachments: HashMap<EntityId, Vec<RelationView>> = HashMap::new();
    for r in graph.relations_of_kind(RelationKind::AttachedTo).await? {
        match r.from_id() {
            Ok(memory) => attachments.entry(memory).or_default().push(r),
            Err(unread) => count(&mut unreadable, RelationNotRead::new(&r, unread)),
        }
    }
    // By the two components that say that it is one. Read before the whole of each, so that none written
    // down between the two reads is taken for one that lacks a part.
    let placed = graph.all_in_parts::<(PlacementView, MemoryView)>().await?;
    let mut lacking: BTreeSet<EntityId> = placed.iter().map(|(placement, _)| placement.id()).collect();
    let mut written = Vec::new();
    for memory in graph.all_in_parts::<PlacedMemory>().await? {
        let id = memory.0.id();
        lacking.remove(&id);
        let closed = graph.component_of::<ClosedView>(&memory.0).await?;
        let attachments = attachments.remove(&id).unwrap_or_default();
        let (_, (.., created)) = &memory;
        let read = outcome_once_read(&memory, closed.as_ref())
            .and_then(|outcome| Ok((created.created()?.unix_millis(), outcome.zip(closed))));
        let Ok((at, ended)) = read else {
            unreadable.insert(id, None);
            continue;
        };
        match Standing::of(ended, attachments) {
            Ok(standing) => written.push(((Reverse(at), id), (memory, standing))),
            Err(unread) => count(&mut unreadable, unread),
        }
    }
    written.sort_by_key(|(key, _)| *key);
    unreadable.extend(attachments.into_keys().chain(lacking).map(|memory| (memory, None)));
    Ok(MemoriesRead { listed: written.into_iter().map(|(_, read)| read).collect(), unreadable })
}
