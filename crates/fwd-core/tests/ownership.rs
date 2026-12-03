//! Who owns a project's records on a node shared by several people (`fwd_core::project_graph`,
//! `ownership`): a project made for a person carries the Commons' `Ownership` naming them and opens
//! by its UUID as any project does; every record made in it carries its owner, whether its graph
//! made the project or opened it; and a project the daemon hosts, and what is made in it, carry
//! none. Under the policy a hosted server's node holds, which admits a person's write only through
//! an `Ownership` naming them, a person makes a project they own and every kind of record in it,
//! and neither a project another owns nor a record in a project they cannot read.

use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::{Context, EntityId, Model};
use ankurah_commons::records::{Ownership, OwnershipView};
use ankurah_jwt_auth::{Duration, JwtAgent, JwtClaims, JwtContext, JwtKeys, PolicyConfig, SigningKeys};
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;
use fwd_core::model::{PrincipalKind, ProjectView, RelationKind};
use fwd_core::ops::{self, CreateTask};
use fwd_core::project_graph::{ProjectGraph, ProjectRecord};
use fwd_core::query::{with_id, with_string};
use fwd_core::{catalog, durable, intentions};
use serde_json::json;
use std::path::Path;
use std::sync::OnceLock;
use uuid::Uuid;

/// A context on a durable node over the SQLite file at `path`, made new when it does not exist.
async fn node_on(path: &Path) -> Result<Context> {
    let node = durable::open(SqliteStorageEngine::open(path).await?).await?;
    Ok(node.context_async(DEFAULT_CONTEXT).await?)
}

/// The root context of a new node under the policy a hosted server's node holds, opened, given
/// its policy and bound as a server's is, and a context on it acting as `person`, with a token
/// signed for the role `person`.
async fn acting_as(person: EntityId) -> Result<(Context, Context)> {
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
    let root = node.context_async(JwtContext::system()).await?;
    catalog::bind_all(&root).await?;
    let claims = JwtClaims {
        sub: person.to_base64(),
        roles: vec!["person".into()],
        email: "person@example.test".into(),
        name: None,
        custom: serde_json::Map::new(),
    };
    let token = keys.sign(&claims, Duration::from_hours(1))?;
    Ok((root, node.context_async(JwtContext::from_claims(claims, token)).await?))
}

/// The owner the record of the project `uuid` names, for each record of it that carries one.
async fn owners_of_project(ctx: &Context, uuid: Uuid) -> Result<Vec<EntityId>> {
    let found: Vec<(ProjectView, OwnershipView)> = ctx.fetch(with_string("uuid = ?", &uuid.to_string())?).await?;
    found.iter().map(|(_, ownership)| Ok(*ownership.owner()?)).collect()
}

/// The owner the record `id` names; none when it carries no `Ownership`.
async fn owner_of(ctx: &Context, id: EntityId) -> Result<Option<EntityId>> {
    let found: Vec<OwnershipView> = ctx.fetch(with_id("id = ?", id)?).await?;
    found.first().map(|ownership| Ok(*ownership.owner()?)).transpose()
}

/// A principal, a task, a subtask with the relation that makes it one, and an intention, made in
/// `graph` through fwd's operations: every way a transaction makes a record
/// (`ProjectTransaction::create` and `create_placed`).
async fn work_in(graph: &ProjectGraph) -> Result<[EntityId; 5]> {
    let person = ops::ensure_principal(graph, "ines", "Ines", PrincipalKind::Human, None).await?;
    let spec = CreateTask { title: "Readers keep their place".into(), ..Default::default() };
    let task = ops::create_task(graph, person, spec).await?;
    let spec = CreateTask { title: "Remember the scroll".into(), under: Some(task), ..Default::default() };
    let subtask = ops::create_task(graph, person, spec).await?;
    let [relation] = graph.relations_from(subtask, Some(RelationKind::SubtaskOf)).await?.try_into().expect("one");
    let words = "When I come back, the list is where I left it.".to_string();
    let (intention, _) = intentions::create(graph, person, "Readers keep their place", words, None).await?;
    Ok([person, task, subtask, relation.id(), intention.id()])
}

#[tokio::test]
async fn a_project_made_for_a_person_carries_their_ownership_and_one_the_daemon_hosts_carries_none() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let ctx = node_on(&dir.path().join("fwd.sqlite")).await?;
    let person = EntityId::from_bytes([7; 32]);
    let (owned, hosted) = (Uuid::new_v4(), Uuid::new_v4());

    let made = ProjectGraph::create_owned(ctx.clone(), owned, "alpha", person).await?;
    assert_eq!(ProjectGraph::open(ctx.clone(), owned).await?.record(), made.record(), "opens by its UUID");
    assert_eq!(owners_of_project(&ctx, owned).await?, vec![person]);

    ProjectGraph::ensure(ctx.clone(), hosted, "beta").await?;
    assert_eq!(owners_of_project(&ctx, hosted).await?, vec![]);
    Ok(())
}

#[tokio::test]
async fn every_record_made_in_an_owned_project_carries_its_owner_and_none_made_in_an_unowned_one_does() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let ctx = node_on(&dir.path().join("fwd.sqlite")).await?;
    let person = EntityId::from_bytes([7; 32]);
    let owned = Uuid::new_v4();

    // The graph that made the project knows its owner; one opened later reads it from the record.
    let made = ProjectGraph::create_owned(ctx.clone(), owned, "alpha", person).await?;
    let opened = ProjectGraph::open(ctx.clone(), owned).await?;
    let hosted = ProjectGraph::ensure(ctx.clone(), Uuid::new_v4(), "beta").await?;

    for (graph, owner, which) in
        [(&made, Some(person), "made"), (&opened, Some(person), "opened"), (&hosted, None, "hosted")]
    {
        for record in work_in(graph).await? {
            assert_eq!(owner_of(&ctx, record).await?, owner, "{which}: {record}");
        }
    }
    Ok(())
}

#[tokio::test]
async fn under_the_hosted_policy_a_person_makes_a_project_they_own_and_not_one_another_owns() -> Result<()> {
    let (person, another) = (EntityId::from_bytes([7; 32]), EntityId::from_bytes([8; 32]));
    let (_, ctx) = acting_as(person).await?;
    let uuid = Uuid::new_v4();

    let made = ProjectGraph::create_owned(ctx.clone(), uuid, "alpha", person).await?;
    assert_eq!(ProjectGraph::open(ctx.clone(), uuid).await?.record(), made.record(), "they read it");
    assert_eq!(owners_of_project(&ctx, uuid).await?, vec![person]);

    let refused = ProjectGraph::create_owned(ctx, Uuid::new_v4(), "beta", another).await.map(|_| ());
    assert!(refused.is_err(), "another's project: {refused:?}");
    Ok(())
}

#[tokio::test]
async fn under_the_hosted_policy_a_person_makes_every_kind_of_record_in_their_project_and_none_in_one_they_cannot_read(
) -> Result<()> {
    let person = EntityId::from_bytes([7; 32]);
    let (root, ctx) = acting_as(person).await?;
    let uuid = Uuid::new_v4();

    // A graph that opens the project reads its owner as the person, through the policy.
    ProjectGraph::create_owned(ctx.clone(), uuid, "alpha", person).await?;
    let graph = ProjectGraph::open(ctx.clone(), uuid).await?;
    for record in work_in(&graph).await? {
        assert_eq!(owner_of(&ctx, record).await?, Some(person), "{record}");
    }

    // A project with no owner, which the server's root context alone reads.
    let beta = Uuid::new_v4();
    let hosted = ProjectGraph::ensure(root, beta, "beta").await?;
    let unread = ProjectRecord { record: hosted.record(), uuid: beta, name: "beta".into() };
    let refused = work_in(&graph.graph_of_project(&unread)).await.map(|_| ());
    assert!(refused.is_err(), "a project they cannot read: {refused:?}");
    Ok(())
}
