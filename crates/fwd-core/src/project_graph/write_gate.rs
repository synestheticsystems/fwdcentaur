//! A graph's writes held to a connection. A page's node keeps nothing durable of its own, and a
//! commit waits for the answer of every durable node its node is joined to. Joined to none, it asks
//! no one and succeeds in the page's memory alone, so that the change looks saved and is lost when
//! the page goes. A graph given a write gate ([`ProjectGraph::with_write_gate`]) knows from it which
//! connection to the node that keeps the records is up, and calls a change saved only when one
//! connection was up from before its commit until after it.
//!
//! A commit that succeeded while its connection did not hold may have left the page with a change
//! that no other node has. Nothing takes that change back while the page lives: its reads answer with
//! it, and an operation that first looks whether its work is done finds it done and commits nothing.
//! So from then on the gate is shut, for the life of the node: no commit passes it, and no operation
//! run through [`ProjectGraph::write`] begins.

use super::{ProjectGraph, ProjectGraphError};
use ankurah::error::{MutationError, RequestError, RetrievalError};
use ankurah::transaction::Transaction;
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// The gate that a graph and the graphs of other projects it gives share.
#[derive(Clone)]
pub(super) struct WriteGate(Arc<Gate>);

struct Gate {
    /// Which connection to the node that keeps the graph's records is up now, by a number that no
    /// other connection of the client's has; none while none is up.
    connection: Box<dyn Fn() -> Option<u64> + Send + Sync>,
    /// Whether the node may hold a change that the one that keeps the records does not have.
    shut: AtomicBool,
    /// Told once, as the gate shuts.
    on_shut: Box<dyn Fn() + Send + Sync>,
}

impl Gate {
    fn check_open(&self) -> Result<(), ProjectGraphError> {
        if self.shut.load(Ordering::Relaxed) {
            return Err(ProjectGraphError::WritesStopped);
        }
        Ok(())
    }

    fn shut(&self) {
        if !self.shut.swap(true, Ordering::Relaxed) {
            (self.on_shut)();
        }
    }
}

impl ProjectGraph {
    /// The graph, its writes held to the connection that `connection` answers is up: each connection
    /// the client makes to the node that keeps the records has a number of its own, and while none is
    /// up `connection` answers none. A write is then refused, with nothing sent, while no connection is
    /// up ([`ProjectGraphError::NotConnected`]), and one during which the connection was lost is
    /// reported as one that may not have reached that node ([`ProjectGraphError::MayNotHaveReached`]),
    /// also where another connection was up by its end. Where such a write's commit succeeded all the
    /// same, this node may be the only one that has the change: `on_shut` is told, once, and every
    /// later write is refused ([`ProjectGraphError::WritesStopped`]).
    ///
    /// The graphs of other projects that this graph gives share the gate. A graph made in any other
    /// way has none, as a [`NodeGraph`](super::NodeGraph)'s have none, and a write through it is
    /// held to no connection.
    pub fn with_write_gate(
        self,
        connection: impl Fn() -> Option<u64> + Send + Sync + 'static,
        on_shut: impl Fn() + Send + Sync + 'static,
    ) -> ProjectGraph {
        let gate = Gate { connection: Box::new(connection), shut: AtomicBool::new(false), on_shut: Box::new(on_shut) };
        ProjectGraph { gate: Some(WriteGate(Arc::new(gate))), ..self }
    }

    /// Runs `operation`, one that writes through this graph or through one it gave, unless the graph's
    /// writes have stopped ([`ProjectGraphError::WritesStopped`]): it then does not begin. The gate
    /// refuses the commits of an operation run by itself too, and never hears of one that finds its
    /// work done and commits nothing, which it may find in a change that only this node has. A graph
    /// whose writes are held to no connection runs every operation.
    pub async fn write<T, E: From<ProjectGraphError>>(
        &self,
        operation: impl Future<Output = Result<T, E>>,
    ) -> Result<T, E> {
        if let Some(WriteGate(gate)) = &self.gate {
            gate.check_open()?;
        }
        operation.await
    }
}

/// Commits `trx`, held to `gate` when there is one, which is asked before the commit and after it.
pub(super) async fn commit(gate: Option<&WriteGate>, trx: Transaction) -> Result<(), ProjectGraphError> {
    let Some(WriteGate(gate)) = gate else { return Ok(trx.commit().await?) };
    if let Err(stopped) = gate.check_open() {
        trx.rollback();
        return Err(stopped);
    }
    let Some(before) = (gate.connection)() else {
        trx.rollback();
        return Err(ProjectGraphError::NotConnected);
    };
    let committed = trx.commit().await;
    let held = (gate.connection)() == Some(before);
    match committed {
        Ok(()) if held => Ok(()),
        Ok(()) => {
            gate.shut();
            Err(ProjectGraphError::MayNotHaveReached(None))
        }
        Err(refused) if held && !cut_off(&refused) => Err(refused.into()),
        Err(unanswered) => Err(ProjectGraphError::MayNotHaveReached(Some(Box::new(unanswered)))),
    }
}

/// Whether a commit ended because the connection was lost while it waited for an answer: the node at
/// the other end may have kept the change all the same. The client may hear of that before the gate
/// does.
fn cut_off(error: &MutationError) -> bool {
    matches!(
        error,
        MutationError::RetrievalError(RetrievalError::RequestError(
            RequestError::InternalChannelClosed | RequestError::ConnectionLost
        ))
    )
}
