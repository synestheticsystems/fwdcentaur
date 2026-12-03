//! Who owns a project's records on a node shared by several people (`fwd_core::project_graph`,
//! `ownership`): a project made for a person carries the Commons' `Ownership` naming them and opens
//! by its UUID as any project does, and a project the daemon hosts carries none.

use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::{Context, EntityId};
use ankurah_commons::records::OwnershipView;
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;
use fwd_core::durable;
use fwd_core::model::ProjectView;
use fwd_core::project_graph::ProjectGraph;
use fwd_core::query::with_string;
use std::path::Path;
use uuid::Uuid;

/// A context on a durable node over the SQLite file at `path`, made new when it does not exist.
async fn node_on(path: &Path) -> Result<Context> {
    let node = durable::open(SqliteStorageEngine::open(path).await?).await?;
    Ok(node.context_async(DEFAULT_CONTEXT).await?)
}

/// The owner the record of the project `uuid` names, for each record of it that carries one.
async fn owners_of(ctx: &Context, uuid: Uuid) -> Result<Vec<EntityId>> {
    let found: Vec<(ProjectView, OwnershipView)> = ctx.fetch(with_string("uuid = ?", &uuid.to_string())?).await?;
    found.iter().map(|(_, ownership)| Ok(*ownership.owner()?)).collect()
}

#[tokio::test]
async fn a_project_made_for_a_person_carries_their_ownership_and_one_the_daemon_hosts_carries_none() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let ctx = node_on(&dir.path().join("fwd.sqlite")).await?;
    let person = EntityId::from_bytes([7; 32]);
    let (owned, hosted) = (Uuid::new_v4(), Uuid::new_v4());

    let made = ProjectGraph::create_owned(ctx.clone(), owned, "alpha", person).await?;
    assert_eq!(ProjectGraph::open(ctx.clone(), owned).await?.record(), made.record(), "opens by its UUID");
    assert_eq!(owners_of(&ctx, owned).await?, vec![person]);

    ProjectGraph::ensure(ctx.clone(), hosted, "beta").await?;
    assert_eq!(owners_of(&ctx, hosted).await?, vec![]);
    Ok(())
}
