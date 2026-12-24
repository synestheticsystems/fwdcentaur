//! The durable nodes fwd opens: the daemon's over its store, and any other a test opens over a store
//! of its own. [`open`] is the one place fwd makes a durable node, and it hands the node out only once
//! the Commons' components that fwd writes are bound on it, so that no client can be the first in the
//! store to use one: such a client's write waits for each name the node lacks (`minted`).

use crate::minted;
use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::storage::StorageEngine;
use ankurah::{Node, PermissiveAgent};
use anyhow::{Context as _, Result};
use std::sync::Arc;

/// A durable node over `storage`, ready to read and write, with the Commons' components that fwd
/// writes bound on it. They are bound at every start: a store that has their definitions already is
/// left as it is, and one that a build without some of them wrote gains those.
pub async fn open<SE>(storage: SE) -> Result<Node<SE, PermissiveAgent>>
where
    SE: StorageEngine + Send + Sync + 'static,
{
    let node = Node::new_durable(Arc::new(storage), PermissiveAgent::new());
    node.wait_ready().await.context("starting a node over the store")?;
    minted::bind(&node.context_async(DEFAULT_CONTEXT).await?).await.context("binding the Commons' components")?;
    Ok(node)
}
