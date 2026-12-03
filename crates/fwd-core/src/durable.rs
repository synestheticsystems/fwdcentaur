//! The durable nodes fwd opens: the daemon's over its store, and any other a tool or a test opens
//! over a store of its own. Each installs the mint of every Commons component fwd uses as soon as
//! its system root is ready: a Commons component names a mint, which Ankurah installs at the
//! component's first use on a node, and a synchronous edit, which installs nothing, fails to bind a
//! component not yet installed. [`open`] is the one place fwd makes a durable node, and it hands the
//! node out only once those mints are installed, so the node holds the Commons' definitions, and the
//! kinds of edge, before any client writes a record that carries them.

use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::storage::StorageEngine;
use ankurah::{Node, PermissiveAgent};
use ankurah_commons::cognition::Intention;
use ankurah_commons::git::Repository;
use ankurah_commons::graph::EdgeKind;
use ankurah_commons::records::{Attribution, Closed, Created, Edited};
use ankurah_commons::text::Quotation;
use anyhow::{anyhow, Context as _, Result};
use std::sync::Arc;

/// A durable node over `storage`: its system root loaded, or created when the store holds none,
/// then given the mint of every Commons component fwd uses. Installing a mint the store holds
/// already changes nothing, so a store is given them at every start.
pub async fn open<SE>(storage: SE) -> Result<Node<SE, PermissiveAgent>>
where
    SE: StorageEngine + Send + Sync + 'static,
{
    let node = Node::new_durable(Arc::new(storage), PermissiveAgent::new());
    node.system.wait_loaded().await?;
    if node.system.root().is_none() {
        tracing::info!("creating the Ankurah system");
        node.system.create().await?;
    }
    node.system.wait_system_ready().await.map_err(|e| anyhow!("the Ankurah system did not become ready: {e}"))?;
    let ctx = node.context_async(DEFAULT_CONTEXT).await?;
    let installed = async {
        ctx.resolve_model_id::<Intention>().await?;
        ctx.resolve_model_id::<Created>().await?;
        ctx.resolve_model_id::<Edited>().await?;
        ctx.resolve_model_id::<Closed>().await?;
        ctx.resolve_model_id::<Attribution>().await?;
        ctx.resolve_model_id::<Quotation>().await?;
        ctx.resolve_model_id::<Repository>().await?;
        ctx.resolve_model_id::<EdgeKind>().await?;
        anyhow::Ok(())
    };
    installed.await.context("installing the mints of the Commons components fwd uses")?;
    Ok(node)
}
