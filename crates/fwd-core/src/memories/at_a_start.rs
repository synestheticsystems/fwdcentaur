//! What an agent is given of its memories as its context starts over: its own, and how many others are
//! attached to its session.

use super::{attached_to_any, Attached, Attachees, MemoriesRead};
use crate::project_graph::ProjectGraph;
use ankurah::EntityId;
use anyhow::Result;
use std::collections::BTreeSet;

/// The memories an agent is given as its context starts over.
#[derive(Debug)]
pub struct AtAStart {
    /// Those attached to the agent itself, in the order [`attached_to_any`] gives them.
    pub own: MemoriesRead<Attached>,
    /// How many its session's subagents have attached that the agent has not, of those that can be
    /// read; none for a reader that is not its session's own thread.
    pub of_subagents: Option<usize>,
    /// How many are attached to the whole session, the agent's own among them, of those that can be
    /// read. A subagent that has none of its own can let none go, so its session is not read, and
    /// this is zero.
    pub of_session: usize,
}

/// What `whose` is given of its memories as its context starts over. Its own are read apart from the
/// rest of its session's, so that one that cannot be read is known to be its own.
pub async fn at_a_start(graph: &ProjectGraph, whose: &Attachees) -> Result<AtAStart> {
    let own = attached_to_any(graph, whose.principals()).await?;
    let (mut of_session, mut of_subagents) = (own.listed.len(), 0);
    if let Some(session) = whose.session().filter(|_| whose.is_own_thread() || !own.listed.is_empty()) {
        let own_ids: BTreeSet<EntityId> =
            own.listed.iter().map(|a| a.memory.0.id()).chain(own.unreadable.keys().copied()).collect();
        let others: BTreeSet<EntityId> = session.difference(whose.principals()).copied().collect();
        for Attached { memory, to, .. } in attached_to_any(graph, &others).await?.listed {
            if own_ids.contains(&memory.0.id()) {
                continue;
            }
            of_session += 1;
            let mut of_agent = false;
            for r in &to {
                of_agent |= whose.of_agent().contains(&r.to_id()?);
            }
            of_subagents += usize::from(!of_agent);
        }
    }
    Ok(AtAStart { own, of_subagents: whose.is_own_thread().then_some(of_subagents), of_session })
}
