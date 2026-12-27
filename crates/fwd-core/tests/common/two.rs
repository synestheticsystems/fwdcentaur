//! Two projects over one store: what the suites on what one project's reads and writes do with another
//! project's records share.

// Some of the suites read no component through the node, name no one of beta's or bring no store.
#![allow(dead_code)]

use ankurah::{policy::DEFAULT_CONTEXT, Context, EntityId};
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;
use fwd_core::durable;
use fwd_core::model::PrincipalKind;
use fwd_core::ops;
use fwd_core::project_graph::ProjectGraph;

/// alpha, whose person is Ines, and beta, whose person is Omar, over one store, and the node's context,
/// through which a test reads one component alone or writes a record no maker of fwd's makes.
pub struct Two {
    pub node: Context,
    pub alpha: ProjectGraph,
    pub beta: ProjectGraph,
    pub ines: EntityId,
    pub omar: EntityId,
}

pub async fn two_over(store: SqliteStorageEngine) -> Result<Two> {
    let node = durable::open(store).await?.context_async(DEFAULT_CONTEXT).await?;
    let alpha = ProjectGraph::ensure(node.clone(), uuid::Uuid::new_v4(), "alpha").await?;
    let beta = ProjectGraph::ensure(node.clone(), uuid::Uuid::new_v4(), "beta").await?;
    let ines = ops::ensure_principal(&alpha, "ines", "Ines", PrincipalKind::Human, None).await?;
    let omar = ops::ensure_principal(&beta, "omar", "Omar", PrincipalKind::Human, None).await?;
    Ok(Two { node, alpha, beta, ines, omar })
}

/// The two over a store in memory.
pub async fn two() -> Result<Two> {
    two_over(SqliteStorageEngine::open_in_memory().await?).await
}
