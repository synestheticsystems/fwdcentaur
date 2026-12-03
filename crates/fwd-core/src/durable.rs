//! The durable nodes fwd opens: the daemon's over its store, a hosted server's under the agent
//! that enforces its access policy, and any other a tool or a test opens over a store of its own.
//! [`open_with`] is the one place fwd makes a durable node. A node is bound to every model fwd uses
//! ([`catalog::bind_all`]) before any client writes a record: the daemon's by [`open`] before it is
//! handed out, a hosted server's by the server once its agent holds the policy, since only then
//! does the agent admit a context.

use crate::catalog;
use ankurah::error::NodeHaltReason;
use ankurah::policy::{PolicyAgent, DEFAULT_CONTEXT};
use ankurah::storage::StorageEngine;
use ankurah::{Node, PermissiveAgent};
use anyhow::Context as _;
use std::sync::Arc;

/// Why a durable node did not open.
#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    /// The node halted while it loaded the store's Ankurah system or made it ready.
    #[error("the node halted as it opened the store's Ankurah system: {0}")]
    Halted(#[from] NodeHaltReason),
    /// The store held no Ankurah system, and the node could not create one.
    #[error("the node could not create an Ankurah system in the store: {0}")]
    NotCreated(#[source] anyhow::Error),
}

/// A durable node over `storage` under `agent`, its system root loaded, or created when the store
/// holds none, and ready. It binds no model.
pub async fn open_with<SE, A>(storage: SE, agent: A) -> Result<Node<SE, A>, OpenError>
where
    SE: StorageEngine + Send + Sync + 'static,
    A: PolicyAgent + Send + Sync + 'static,
{
    let node = Node::new_durable(Arc::new(storage), agent);
    node.system.wait_loaded().await?;
    if node.system.root().is_none() {
        tracing::info!("creating the Ankurah system");
        node.system.create().await.map_err(OpenError::NotCreated)?;
    }
    node.system.wait_system_ready().await?;
    Ok(node)
}

/// A durable node over `storage` that answers whatever a connected client asks, as the daemon's
/// does, bound to every model fwd uses. Binding a model the store holds already changes nothing,
/// so a store is bound at every start.
pub async fn open<SE>(storage: SE) -> anyhow::Result<Node<SE, PermissiveAgent>>
where
    SE: StorageEngine + Send + Sync + 'static,
{
    let node = open_with(storage, PermissiveAgent::new()).await?;
    let ctx = node.context_async(DEFAULT_CONTEXT).await?;
    catalog::bind_all(&ctx).await.context("binding the models fwd uses")?;
    Ok(node)
}
