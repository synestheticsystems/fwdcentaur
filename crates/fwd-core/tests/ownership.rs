//! Who owns a project's records on a node shared by several people (`fwd_core::project_graph`,
//! `ownership`): a project made for a person carries the Commons' `Ownership` naming them and opens
//! by its UUID as any project does, and a project the daemon hosts carries none. Under the policy
//! a hosted server's node holds, which admits a person's write only through an `Ownership` naming
//! them, a person makes a project they own, and not one another person owns.

use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::{Context, EntityId, Model};
use ankurah_commons::records::{Ownership, OwnershipView};
use ankurah_jwt_auth::{Duration, JwtAgent, JwtClaims, JwtContext, JwtKeys, PolicyConfig, SigningKeys};
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;
use fwd_core::model::ProjectView;
use fwd_core::project_graph::ProjectGraph;
use fwd_core::query::with_string;
use fwd_core::{catalog, durable};
use serde_json::json;
use std::path::Path;
use std::sync::OnceLock;
use uuid::Uuid;

/// A context on a durable node over the SQLite file at `path`, made new when it does not exist.
async fn node_on(path: &Path) -> Result<Context> {
    let node = durable::open(SqliteStorageEngine::open(path).await?).await?;
    Ok(node.context_async(DEFAULT_CONTEXT).await?)
}

/// A context acting as `person`, with a token signed for the role `person`, on a new node under
/// the policy a hosted server's node holds, opened, given its policy and bound as a server's is.
async fn acting_as(person: EntityId) -> Result<Context> {
    // One key for the run: an RSA key takes a moment to make.
    static KEY: OnceLock<String> = OnceLock::new();
    let keys = SigningKeys::from_pem(KEY.get_or_init(|| SigningKeys::generate().unwrap().private_key_pem().unwrap()))?;
    let agent = JwtAgent::new_ephemeral();
    agent.set_keys(JwtKeys::Signing(keys.clone()));
    let node = durable::open_with(SqliteStorageEngine::open_in_memory().await?, agent.clone()).await?;
    let rule = json!({ "read": "read", "write": "write", "scope": [{ "filter": "owner = $jwt.sub" }] });
    let policy: PolicyConfig = serde_json::from_value(json!({
        "roles": { "person": ["read", "write"] },
        "collections": serde_json::Map::from_iter([(Ownership::descriptor().label.to_string(), rule)]),
    }))?;
    agent.set_policy(&node, &policy).await?;
    catalog::bind_all(&node.context_async(JwtContext::system()).await?).await?;
    let claims = JwtClaims {
        sub: person.to_base64(),
        roles: vec!["person".into()],
        email: "person@example.test".into(),
        name: None,
        custom: serde_json::Map::new(),
    };
    let token = keys.sign(&claims, Duration::from_hours(1))?;
    Ok(node.context_async(JwtContext::from_claims(claims, token)).await?)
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

#[tokio::test]
async fn under_the_hosted_policy_a_person_makes_a_project_they_own_and_not_one_another_owns() -> Result<()> {
    let (person, another) = (EntityId::from_bytes([7; 32]), EntityId::from_bytes([8; 32]));
    let ctx = acting_as(person).await?;
    let uuid = Uuid::new_v4();

    let made = ProjectGraph::create_owned(ctx.clone(), uuid, "alpha", person).await?;
    assert_eq!(ProjectGraph::open(ctx.clone(), uuid).await?.record(), made.record(), "they read it");
    assert_eq!(owners_of(&ctx, uuid).await?, vec![person]);

    let refused = ProjectGraph::create_owned(ctx, Uuid::new_v4(), "beta", another).await.map(|_| ());
    assert!(refused.is_err(), "another's project: {refused:?}");
    Ok(())
}
