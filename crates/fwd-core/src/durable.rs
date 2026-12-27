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

#[cfg(test)]
mod tests {
    use super::*;
    use ankurah_storage_sqlite::SqliteStorageEngine;
    use rusqlite::{Connection, OpenFlags};
    use std::collections::BTreeSet;

    /// A new store holds the definition of each of the Commons' components that fwd writes once its node
    /// is handed out, before anything is read from it or written to it. The daemon's own reads would
    /// install some of them later, so what a client meets there (tests/first_writer.rs of the command)
    /// does not show that each is bound here.
    #[tokio::test]
    async fn a_node_is_handed_out_with_each_of_the_commons_components_bound() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("fwd.sqlite");
        let _node = open(SqliteStorageEngine::open(&path).await?).await?;
        let store = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let mut read = store.prepare("SELECT name FROM _ankurah_model")?;
        let defined = read.query_map([], |row| row.get(0))?.collect::<rusqlite::Result<BTreeSet<String>>>()?;
        let written = [
            "AcceptanceCriteria",
            "Attribution",
            "Closed",
            "Created",
            "Description",
            "Edited",
            "Intention",
            "Labels",
            "Message",
            "Priority",
            "Quotation",
            "Reason",
            "Repository",
            "Title",
        ];
        assert_eq!(defined, written.map(String::from).into());
        Ok(())
    }
}
