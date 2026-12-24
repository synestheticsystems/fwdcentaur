//! The durable nodes fwd opens: the daemon's over its store, and any other a test opens over a store
//! of its own. [`open`] is the one place fwd makes a durable node.

use ankurah::storage::StorageEngine;
use ankurah::{Node, PermissiveAgent};
use anyhow::{Context as _, Result};
use std::sync::Arc;

/// A durable node over `storage`, ready: it has read what the store holds of the components it knows.
pub async fn open<SE>(storage: SE) -> Result<Node<SE, PermissiveAgent>>
where
    SE: StorageEngine + Send + Sync + 'static,
{
    let node = Node::new_durable(Arc::new(storage), PermissiveAgent::new());
    node.wait_ready().await.context("starting a node over the store")?;
    Ok(node)
}
