//! The active hours of a session (`active_hours`): the first command of an hour records it, once for each
//! project, session and hour (`opening`), and a session's are read together, each once, whichever project
//! and whichever id of the session they were recorded under (`reading`), both on a store too large to read
//! whole as well (`store_too_large`). The hours from before fwd recorded any are written once, from what a
//! project's records show (`past`).

mod opening;
mod past;
mod reading;
mod records;
mod store_too_large;

// What this suite shares with others of the crate lies beside this folder, not in it.
#[path = "../common/mod.rs"]
mod common;

use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::{EntityId, View};
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;
use fwd_core::active_hours;
use fwd_core::durable;
use fwd_core::model::{ActiveHour, ActiveHourView, AgentRole};
use fwd_core::ops;
use fwd_core::project_graph::{ProjectGraph, ProjectGraphError};
use fwd_core::session_key::{self, AppRecord};
use fwd_core::subject::{Issuer, Session};
use uuid::Uuid;

/// The issuers of the tests' sessions, words no source holds, so that what is asserted here is so of
/// issuers the code has never heard of.
static ISSUER: Issuer = Issuer::new("kite7");
static ANOTHER: Issuer = Issuer::new("yak3");

const HOUR: i64 = 3_600_000;
/// Ten in the morning of 2026-11-13, in UTC.
const TEN: i64 = 1_794_564_000_000;

/// alpha and beta over `store`.
async fn two_over(store: SqliteStorageEngine) -> Result<[ProjectGraph; 2]> {
    let ctx = durable::open(store).await?.context_async(DEFAULT_CONTEXT).await?;
    let alpha = ProjectGraph::ensure(ctx.clone(), Uuid::new_v4(), "alpha").await?;
    Ok([alpha, ProjectGraph::ensure(ctx, Uuid::new_v4(), "beta").await?])
}

/// The session and the hour of each record of `graph`'s project, in order, one for each record.
async fn recorded(graph: &ProjectGraph) -> Result<Vec<(String, i64)>> {
    let mut hours = Vec::new();
    for view in graph.all::<ActiveHourView>().await? {
        let ActiveHour { project, session, hour } = view.to_model()?;
        assert_eq!(project, graph.project());
        hours.push((session, hour));
    }
    hours.sort();
    Ok(hours)
}

/// Records `conversation` for `session`, a session of [`ISSUER`]'s, as the first command that carries the two
/// together does.
async fn record_conversation(graph: &ProjectGraph, conversation: &str, session: &Session) -> Result<()> {
    let listed = |_: &str| AppRecord::Lists(vec![conversation.into()]);
    let found = session_key::find(graph, conversation, Some(session.key()), listed).await?;
    found.recording.expect("the conversation is recorded for no session").write(graph, &ISSUER).await?;
    Ok(())
}

/// An agent of the project, bound to the agent `id` of `session`.
async fn agent(graph: &ProjectGraph, name: &str, session: &Session, id: &str) -> Result<EntityId> {
    let subject = ISSUER.agent(session.key(), id)?.to_string();
    ops::add_principal(graph, name, Some(AgentRole::Implementer), None, None, None, Some(&subject)).await
}
