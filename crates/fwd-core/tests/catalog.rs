//! The models fwd uses, bound into a durable node (`fwd_core::catalog::bind_all`): a node
//! `durable::open_with` opens holds none of their definitions until it is bound, as a hosted
//! server's is bound only once its agent holds the policy; binding gives it one of each; and a
//! store bound again at its next start keeps one of each.

use ankurah::core::schema::catalog::SysModelRowView;
use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::{Context, Model, PermissiveAgent};
use ankurah_commons::cognition::Intention;
use ankurah_commons::git::Repository;
use ankurah_commons::graph::EdgeKind;
use ankurah_commons::records::{Attribution, Closed, Created, Edited, Ownership};
use ankurah_commons::text::Quotation;
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;
use fwd_core::model::{
    CodeAnchor, Decision, FormerId, Message, Migrated, Notification, Placement, Principal, Project, Relation, Scope,
    Task,
};
use fwd_core::query::with_string;
use fwd_core::{catalog, durable};

/// The label of each model a client of fwd reads or writes records of.
fn labels() -> [&'static str; 21] {
    [
        Project::descriptor().label,
        Principal::descriptor().label,
        Task::descriptor().label,
        Relation::descriptor().label,
        CodeAnchor::descriptor().label,
        Message::descriptor().label,
        Notification::descriptor().label,
        Scope::descriptor().label,
        Decision::descriptor().label,
        Placement::descriptor().label,
        Migrated::descriptor().label,
        FormerId::descriptor().label,
        Intention::descriptor().label,
        Created::descriptor().label,
        Edited::descriptor().label,
        Closed::descriptor().label,
        Attribution::descriptor().label,
        Quotation::descriptor().label,
        Repository::descriptor().label,
        EdgeKind::descriptor().label,
        Ownership::descriptor().label,
    ]
}

/// How many definitions the node `ctx` is a context on holds under each of [`labels`].
async fn definitions(ctx: &Context) -> Result<Vec<(&'static str, usize)>> {
    let mut counted = Vec::new();
    for label in labels() {
        let held: Vec<SysModelRowView> = ctx.fetch(with_string("label = ?", label)?).await?;
        counted.push((label, held.len()));
    }
    Ok(counted)
}

#[tokio::test]
async fn a_node_holds_one_definition_of_each_model_fwd_uses_once_bound_and_after_its_next_start() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("fwd.sqlite");

    {
        let node = durable::open_with(SqliteStorageEngine::open(&path).await?, PermissiveAgent::new()).await?;
        let ctx = node.context_async(DEFAULT_CONTEXT).await?;
        assert!(definitions(&ctx).await?.iter().all(|(_, held)| *held == 0), "open_with binds nothing");
        catalog::bind_all(&ctx).await?;
        assert_eq!(definitions(&ctx).await?, labels().map(|label| (label, 1)), "bound");
    }

    // The next start binds the store again, as the daemon's and a hosted server's do at each start.
    let node = durable::open(SqliteStorageEngine::open(&path).await?).await?;
    let ctx = node.context_async(DEFAULT_CONTEXT).await?;
    assert_eq!(definitions(&ctx).await?, labels().map(|label| (label, 1)), "bound again");
    Ok(())
}
