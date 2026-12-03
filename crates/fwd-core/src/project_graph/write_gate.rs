//! A graph's writes held to a connection. A page's node keeps nothing durable of its own, so a
//! change it commits while it is not connected to the node that keeps its records lives only in
//! the page's memory, and is lost when the page goes. A graph given a write gate
//! ([`ProjectGraph::with_write_gate`]) writes only while the gate is open, and says when the gate
//! closed while a change was committed.

use super::{ProjectGraph, ProjectGraphError};
use ankurah::transaction::Transaction;
use std::sync::Arc;

/// Whether a graph's writes may be made now: open while the client is connected to the node that
/// keeps its records.
#[derive(Clone)]
pub(super) struct WriteGate(Arc<dyn Fn() -> bool + Send + Sync>);

impl ProjectGraph {
    /// The graph, its writes held to `gate`: a transaction's commit is refused while the gate is
    /// closed ([`ProjectGraphError::NotConnected`]), and one during which it closed is reported as
    /// one that may not have reached the node that keeps the records
    /// ([`ProjectGraphError::MayNotHaveReached`]). The graphs it opens on other projects keep it.
    pub fn with_write_gate(self, gate: Arc<dyn Fn() -> bool + Send + Sync>) -> ProjectGraph {
        ProjectGraph { gate: Some(WriteGate(gate)), ..self }
    }
}

/// Commits `trx`, held to `gate` when there is one: the gate is read before the commit and again
/// after it.
pub(super) async fn commit(gate: Option<&WriteGate>, trx: Transaction) -> Result<(), ProjectGraphError> {
    let Some(WriteGate(open)) = gate else { return Ok(trx.commit().await?) };
    if !open() {
        trx.rollback();
        return Err(ProjectGraphError::NotConnected);
    }
    trx.commit().await?;
    if !open() {
        return Err(ProjectGraphError::MayNotHaveReached);
    }
    Ok(())
}
