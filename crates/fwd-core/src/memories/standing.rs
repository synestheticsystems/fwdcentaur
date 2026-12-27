//! Where a memory stands: whether it ended, whom it is attached to and whom it was detached from,
//! with when, by whom and why. It is what a reader who finds a memory that is not attached to them is
//! told before the memory itself.

use super::{outcome_once_read, MemoriesRead, Outcome, PlacedMemory};
use crate::model::{RelationKind, RelationView};
use crate::project_graph::ProjectGraph;
use crate::rules;
use ankurah::property::PropertyAccessError;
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
    /// Where `memory` stands, from its `Closed` and every attachment there has been of it.
    fn of(
        memory: &PlacedMemory,
        closed: Option<ClosedView>,
        attachments: Vec<RelationView>,
    ) -> Result<Standing, PropertyAccessError> {
        let ended = outcome_once_read(memory, closed.as_ref())?.zip(closed);
        let (mut attached, mut detached) = (Vec::new(), Vec::new());
        for r in attachments {
            r.to_id()?;
            match rules::holds(RelationKind::AttachedTo, r.status()?) {
                true => attached.push((r.created()?, r)),
                false => detached.push(((r.closed()?, r.created()?), r)),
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

/// Where the memory `memory` stands, whichever project it is in.
pub async fn standing(graph: &ProjectGraph, memory: &PlacedMemory) -> Result<Standing> {
    let closed = graph.component_of::<ClosedView>(&memory.0).await?;
    let attachments = graph.relations_from(memory.0.id(), Some(RelationKind::AttachedTo)).await?;
    Ok(Standing::of(memory, closed, attachments)?)
}

/// Every memory of the graph's project with where it stands, by when it was written down, the newest
/// first, and of two written down at the same moment the lesser id first. The attachments, which live
/// with the memories in the project, are read at once. A memory that an attachment names and the read
/// did not find whole is among those that could not be read.
pub async fn of_project(graph: &ProjectGraph) -> Result<MemoriesRead<(PlacedMemory, Standing)>> {
    let mut unreadable = BTreeSet::new();
    let mut attachments: HashMap<EntityId, Vec<RelationView>> = HashMap::new();
    for r in graph.fetch::<RelationView>("kind = 'attached_to'").await? {
        match r.from_id() {
            Ok(memory) => attachments.entry(memory).or_default().push(r),
            Err(_) => {
                unreadable.insert(r.id());
            }
        }
    }
    let mut written = Vec::new();
    for memory in graph.all::<PlacedMemory>().await? {
        let id = memory.0.id();
        let closed = graph.component_of::<ClosedView>(&memory.0).await?;
        let (_, (.., created)) = &memory;
        let read = Standing::of(&memory, closed, attachments.remove(&id).unwrap_or_default())
            .and_then(|standing| Ok((created.created()?.unix_millis(), standing)));
        match read {
            Ok((at, standing)) => written.push(((Reverse(at), id), (memory, standing))),
            Err(_) => {
                unreadable.insert(id);
            }
        }
    }
    written.sort_by_key(|(key, _)| *key);
    unreadable.extend(attachments.into_keys());
    Ok(MemoriesRead { listed: written.into_iter().map(|(_, read)| read).collect(), unreadable })
}
