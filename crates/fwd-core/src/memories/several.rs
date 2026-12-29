//! One act on several memories: all of them that are in one project are written in one transaction, or
//! none, and each project's in its own, since a transaction changes its own project's records alone.

use super::PlacedMemory;
use crate::ops;
use crate::project_graph::{ProjectGraph, ProjectTransaction};
use crate::rules::short_id;
use ankurah::EntityId;
use anyhow::{Context, Result};

/// `memories`, each once, in the order given.
pub(super) fn each_once(memories: &[PlacedMemory]) -> Vec<&PlacedMemory> {
    let mut each: Vec<&PlacedMemory> = Vec::with_capacity(memories.len());
    for memory in memories {
        if each.iter().all(|m| m.0.id() != memory.0.id()) {
            each.push(memory);
        }
    }
    each
}

/// What is done to one memory of several, with all that was read before anything is written. It is a type
/// and no async closure, since a command that the daemon runs for an MCP caller is a future that passes
/// between threads, and the compiler takes none that holds such a closure for one that may.
pub(super) trait Act {
    /// What it came to.
    type Written;

    /// Writes it in `trx`, a transaction of the project `memory` is in.
    async fn write(self, trx: &ProjectTransaction, memory: &PlacedMemory) -> Result<Self::Written>;
}

/// An act on one memory, and its place among the acts done with it.
struct ActOn<'a, A> {
    place: usize,
    memory: &'a PlacedMemory,
    act: A,
}

/// Writes `acts`, each on the memory beside it, in one transaction for each project the memories are
/// in. What each came to, in the order of `acts`. Where a later project's fails, the error says which
/// memories were `done` (`detached`) and which were not.
pub(super) async fn in_each_project<A: Act>(
    graph: &ProjectGraph,
    acts: Vec<(&PlacedMemory, A)>,
    done: &str,
) -> Result<Vec<A::Written>> {
    let ids: Vec<EntityId> = acts.iter().map(|(memory, _)| memory.0.id()).collect();
    let mut projects: Vec<(ProjectGraph, Vec<ActOn<A>>)> = Vec::new();
    for (place, (memory, act)) in acts.into_iter().enumerate() {
        let act = ActOn { place, memory, act };
        match projects.iter_mut().find(|(there, _)| there.owns(&memory.0)) {
            Some((_, of_it)) => of_it.push(act),
            None => projects.push((graph.graph_of(&memory.0)?, vec![act])),
        }
    }
    let mut written: Vec<(usize, A::Written)> = Vec::with_capacity(ids.len());
    for (there, of_it) in projects {
        let project = async {
            let trx = there.begin();
            let mut made = Vec::with_capacity(of_it.len());
            for ActOn { place, memory, act } in of_it {
                made.push((place, act.write(&trx, memory).await?));
            }
            trx.commit().await?;
            anyhow::Ok(made)
        };
        match project.await {
            Ok(made) => written.extend(made),
            Err(error) if written.is_empty() => return Err(error),
            Err(error) => {
                let named = |was: bool| {
                    let those = ids.iter().enumerate().filter(|(i, _)| written.iter().any(|(w, _)| w == i) == was);
                    ops::and_list(&those.map(|(_, id)| short_id(id)).collect::<Vec<_>>())
                };
                let said =
                    format!("{done}: {}; not {done}, since a later project's failed: {}", named(true), named(false));
                return Err(error).context(said);
            }
        }
    }
    written.sort_by_key(|(place, _)| *place);
    Ok(written.into_iter().map(|(_, made)| made).collect())
}
