//! A session keyed by the desktop app's id for it, so that it outlives its conversations
//! (docs/DECISIONS.md, D276, D277 and D278; `session_key`): an agent named in one conversation acts
//! as the same principal in the next, whatever names a conversation finds its session, principals
//! bound under the ids of the conversations the app's record lists move to the key by the rules
//! that bind a principal, what stays is said, nothing joins a session the app's record of it does
//! not list, and each of these answers on a store too large to read whole that holds no record of a
//! conversation yet. Two projects share one store, in memory but where a test runs a command or
//! reads the store beside a write it has paused, as the daemon keeps every project; what the app's
//! record lists is given to each call, as the CLI reads it.

mod catch_up;
mod finding;
mod first_contact;
mod retired;
mod store_too_large;

// What this suite shares with others of the crate lies beside this folder, not in it.
#[path = "../common/mod.rs"]
mod common;

use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::EntityId;
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;
use fwd_core::durable;
use fwd_core::model::*;
use fwd_core::ops;
use fwd_core::project_graph::ProjectGraph;
use fwd_core::session_key::{self, AppRecord, Key, LeftBehind, NotVouched, Origin, Why};
use fwd_core::subject::{self, Issuer, MAIN};
use std::future::Future;
use std::pin::Pin;
use std::task::Poll;

/// The issuer of the subjects of the tests' agents, a word no source holds, so that every scenario
/// here runs for an issuer the code has never heard of.
static ISSUER: Issuer = Issuer::new("kite7");
/// Another issuer, whose sessions no command here records a conversation of: what is bound under it
/// stays as it is, whichever ids it shares with [`ISSUER`]'s.
static ANOTHER: Issuer = Issuer::new("yak3");
/// The app's id for the session the tests' agents run in.
const X: &str = "local_0a0a0a0a-0a0a-4a0a-8a0a-0a0a0a0a0a0a";
/// The app's id for another session.
const Y: &str = "local_99999999-0000-4000-8000-000000000000";
/// The session's first conversation, the one a rewind started, a later one, and one an engine
/// started from inside it runs in.
const C1: &str = "11111111-1111-4111-8111-111111111111";
const C2: &str = "22222222-2222-4222-8222-222222222222";
const C3: &str = "33333333-3333-4333-8333-333333333333";
const NESTED: &str = "99999999-9999-4999-8999-999999999999";

/// alpha and beta over one store.
struct Two {
    alpha: ProjectGraph,
    beta: ProjectGraph,
}

/// alpha and beta over one store in memory.
async fn two() -> Result<Two> {
    two_over(SqliteStorageEngine::open_in_memory().await?).await
}

/// alpha and beta over `store`.
async fn two_over(store: SqliteStorageEngine) -> Result<Two> {
    let node = durable::open(store).await?;
    let ctx = node.context_async(DEFAULT_CONTEXT).await?;
    let alpha = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "alpha").await?;
    let beta = ProjectGraph::ensure(ctx, uuid::Uuid::new_v4(), "beta").await?;
    Ok(Two { alpha, beta })
}

/// alpha and beta over one store in a file in `folder`, which gives out several connections at
/// once, as the daemon's store does: a command or a reading gets one while a write that a test has
/// paused holds another, where a store in memory has the one.
async fn two_in(folder: &tempfile::TempDir) -> Result<Two> {
    two_over(SqliteStorageEngine::open(folder.path().join("store-0.10.sqlite")).await?).await
}

/// What the app's record lists, the latest first.
fn lists(conversations: &[&str]) -> AppRecord {
    AppRecord::Lists(conversations.iter().map(|c| c.to_string()).collect())
}

/// The key of the session a command runs in that carries `conversation` and the app's id `app`, the
/// app's record listing what `record` says, and what recording it left behind, as the CLI finds and
/// writes it.
async fn command(
    graph: &ProjectGraph,
    conversation: &str,
    app: Option<&str>,
    record: AppRecord,
) -> Result<(Key, Vec<LeftBehind>)> {
    let found = session_key::find(graph, conversation, app, |_| record).await?;
    let left = match found.recording {
        Some(recording) => recording.write(graph, &ISSUER).await?,
        None => Vec::new(),
    };
    Ok((found.key, left))
}

/// The key a command finds where the graph answers alone: reading the app's record would fail it.
async fn recorded_key(graph: &ProjectGraph, conversation: &str, app: Option<&str>) -> Result<Key> {
    let found = session_key::find(graph, conversation, app, |app| panic!("the app's record of {app} was read")).await?;
    assert!(found.recording.is_none(), "nothing to record");
    Ok(found.key)
}

fn app_key() -> Key {
    Key { id: X.into(), origin: Origin::App }
}

/// Names the agent `subject` runs as `name` in `graph`'s project, with `role`.
async fn name(graph: &ProjectGraph, subject: &str, name: &str, role: AgentRole) -> Result<EntityId> {
    ops::add_principal(graph, name, Some(role), None, None, None, Some(subject)).await
}

/// The principal a command carrying `subject` acts as in `graph`'s project.
async fn acting(graph: &ProjectGraph, subject: &str) -> Result<Option<EntityId>> {
    subject::caller(graph, subject, None).await
}

/// `fwd principal add <name>`, with `role` where one is given, as the agent `subject` runs it in
/// `graph`'s project, acting as the principal bound to it: how a retired principal comes back.
async fn add_as(graph: &ProjectGraph, subject: &str, name: &str, role: Option<AgentRole>) -> Result<EntityId> {
    let acting = acting(graph, subject).await?;
    ops::add_principal(graph, name, role, None, None, acting, Some(subject)).await
}

async fn bound_subject(graph: &ProjectGraph, principal: EntityId) -> Result<Option<String>> {
    Ok(graph.get::<PrincipalView>(principal).await?.subject()?)
}

/// Binds `principal`, of `graph`'s project, to `subject`, as a move does.
async fn bind(graph: &ProjectGraph, principal: EntityId, subject: &str) -> Result<()> {
    let trx = graph.begin();
    trx.edit(&graph.get::<PrincipalView>(principal).await?)?.subject()?.set(&Some(subject.to_string()))?;
    Ok(trx.commit().await?)
}

/// The principals of `graph`'s project bound to `subject`, in id order.
async fn bound_to(graph: &ProjectGraph, subject: &str) -> Result<Vec<EntityId>> {
    let principals = ops::principals(graph).await?;
    let mut bound: Vec<EntityId> = subject::bound_to(&principals, subject).iter().map(|p| p.id()).collect();
    bound.sort();
    Ok(bound)
}

/// How many conversations the node records, in every project.
async fn records(t: &Two) -> Result<usize> {
    Ok(t.alpha.all::<SessionConversationView>().await?.len() + t.beta.all::<SessionConversationView>().await?.len())
}

fn under(key: &str, agent: &str) -> String {
    ISSUER.agent(key, agent).expect("a subject").to_string()
}

/// Binds three principals of `graph`'s project to agents of [`ANOTHER`]'s session under `key`: its
/// own thread by each of its two spellings, and a subagent. Gives each with its subject, for
/// [`unmoved`].
async fn of_another_issuer(graph: &ProjectGraph, key: &str) -> Result<Vec<(EntityId, String)>> {
    let mut theirs = Vec::new();
    for (handle, agent) in [("theirs-by-key", key), ("theirs-main", MAIN), ("theirs-sub", "a1")] {
        let subject = ANOTHER.agent(key, agent)?.to_string();
        theirs.push((name(graph, &subject, handle, AgentRole::Implementer).await?, subject));
    }
    Ok(theirs)
}

/// Fails the test where one of `theirs`, which [`of_another_issuer`] bound, is bound to another
/// subject now.
async fn unmoved(graph: &ProjectGraph, theirs: &[(EntityId, String)]) -> Result<()> {
    for (principal, subject) in theirs {
        assert_eq!(bound_subject(graph, *principal).await?.as_ref(), Some(subject));
    }
    Ok(())
}

/// Moves to `subject` what the catch-up finds for it in `graph`'s project, as a command that found
/// no principal under it does: whether it moved one.
async fn catch_up(graph: &ProjectGraph, subject: &str) -> Result<bool> {
    let found = session_key::catch_up(graph, subject, &ops::principals(graph).await?).await?;
    let moved = found.moves();
    found.commit(graph).await?;
    Ok(moved)
}

/// Runs `task` as far as its next pause, so that a test reads what the store holds meanwhile:
/// its answer, once it has ended.
async fn step<T>(task: &mut Pin<&mut impl Future<Output = T>>) -> Option<T> {
    match std::future::poll_fn(|cx| Poll::Ready(task.as_mut().poll(cx))).await {
        Poll::Ready(answer) => Some(answer),
        Poll::Pending => None,
    }
}

/// Waits a few milliseconds, the unit a conversation's first command and a principal's last write
/// are dated in, so that what is dated next is dated later.
async fn later() {
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
}
