//! A graph's writes held to a connection. A page's node keeps nothing durable of its own, and a
//! commit waits for the answer of every durable node its node is joined to. Joined to none, it asks
//! no one and succeeds in the page's memory alone, so that the change looks saved and is lost when
//! the page goes. A graph given a write gate ([`ProjectGraph::with_write_gate`]) knows from it which
//! connection to the node that keeps the records is up, and calls a change saved only when one
//! connection was up from before its commit until after it.

use super::{ProjectGraph, ProjectGraphError};
use ankurah::error::{MutationError, RequestError, RetrievalError};
use ankurah::transaction::Transaction;
use std::sync::Arc;

/// Which connection to the node that keeps a graph's records is up now, by a number that no other
/// connection of the client's has; none while none is up.
#[derive(Clone)]
pub(super) struct WriteGate(Arc<dyn Fn() -> Option<u64> + Send + Sync>);

impl ProjectGraph {
    /// The graph, its writes held to the connection that `gate` answers is up: each connection the
    /// client makes to the node that keeps the records has a number of its own, and while none is up
    /// `gate` answers none. A write is then refused, with nothing sent, while no connection is up
    /// ([`ProjectGraphError::NotConnected`]), and one during which the connection was lost is reported
    /// as one that may not have reached that node ([`ProjectGraphError::MayNotHaveReached`]), also
    /// where another connection was up by its end.
    ///
    /// The graphs of other projects that this graph gives keep the gate. A graph made in any other
    /// way has none, as a [`NodeGraph`](super::NodeGraph)'s have none, and a write through it is
    /// held to no connection.
    pub fn with_write_gate(self, gate: impl Fn() -> Option<u64> + Send + Sync + 'static) -> ProjectGraph {
        ProjectGraph { gate: Some(WriteGate(Arc::new(gate))), ..self }
    }
}

/// Commits `trx`, held to `gate` when there is one, which is asked before the commit and after it.
pub(super) async fn commit(gate: Option<&WriteGate>, trx: Transaction) -> Result<(), ProjectGraphError> {
    let Some(WriteGate(connection)) = gate else { return Ok(trx.commit().await?) };
    let Some(before) = connection() else {
        trx.rollback();
        return Err(ProjectGraphError::NotConnected);
    };
    let committed = trx.commit().await;
    let held = connection() == Some(before);
    match committed {
        Ok(()) if held => Ok(()),
        Err(refused) if held && !cut_off(&refused) => Err(refused.into()),
        unknown => Err(ProjectGraphError::MayNotHaveReached(unknown.err().map(Box::new))),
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
