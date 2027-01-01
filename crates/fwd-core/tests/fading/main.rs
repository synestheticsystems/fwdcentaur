//! How old what a session holds is to it (`fading`): a thing's age is counted in the hours in which the
//! session's agents ran commands, as the store holds them (`age`); and how far it has faded by that age, by
//! its kind (`lines`); and when a session last used each thing it holds (`last_uses`), by work on it of each
//! kind (`uses`) and by naming it among few others (`mentions`), with what cannot be read said as not known
//! (`not_known`), on a store too large to read whole too.

mod age;
mod lines;
mod mentions;
mod not_known;
mod records;
mod store_too_large;
mod uses;

// What this suite shares with others of the crate lies beside this folder, not in it.
#[path = "../common/mod.rs"]
mod common;
#[path = "../common/message.rs"]
mod message;

use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::property::{Json, Ref};
use ankurah::EntityId;
use ankurah_commons::records::{AcceptanceCriteria, Labels, Priority};
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::{Context, Result};
use fwd_core::active_hours;
use fwd_core::durable;
use fwd_core::fading::{self, Age, Fading, HeldKind, LastUses, UseKind};
use fwd_core::last_uses::{self, HeldThing};
use fwd_core::model::*;
use fwd_core::ops;
use fwd_core::project_graph::{NewRecord, ProjectGraph, IDS_PER_READ};
use fwd_core::session_view::{self, List, Reader, RowAge};
use fwd_core::subject::{Agent, Issuer, Session, MAIN};
use fwd_core::working_set::Known;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

/// The issuer of the tests' sessions, a word no source holds, so that what is asserted here is so of an
/// issuer the code has never heard of.
static ISSUER: Issuer = Issuer::new("kite7");

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
/// The midnight, in UTC, that begins Friday 2026-11-13.
const FRIDAY: i64 = 1_794_528_000_000;
const MONDAY: i64 = FRIDAY + 3 * DAY;

/// The moment `hour`:`minute` of `day`.
const fn at(day: i64, hour: i64, minute: i64) -> i64 {
    day + hour * HOUR + minute * MINUTE
}

/// A project in a store in memory.
async fn project() -> Result<ProjectGraph> {
    let store = SqliteStorageEngine::open_in_memory().await?;
    let ctx = durable::open(store).await?.context_async(DEFAULT_CONTEXT).await?;
    Ok(ProjectGraph::ensure(ctx, Uuid::new_v4(), "alpha").await?)
}

/// The agent `id` of `session` runs a command at `at`, whose subject names both.
async fn runs_a_command(graph: &ProjectGraph, session: &Session, id: &str, at: i64) -> Result<()> {
    let agent = Agent::read(&format!("{session}/{id}")).context("an agent's subject")?;
    Ok(active_hours::open(graph, agent.session(), at).await?)
}

/// A question that `by` asks of no one in particular at `at`.
async fn asked_at(graph: &ProjectGraph, by: EntityId, at: i64) -> Result<()> {
    let (placement, said, made, routing) = message::by_hand(graph.project(), by, at, "Is the retry capped?");
    let trx = graph.begin();
    let asking = MessageRouting { context: Json::new(json!({"asks": "project"})), ..routing };
    trx.create(&(placement, said, made, asking)).await?;
    Ok(trx.commit().await?)
}

/// The age in `session` of a thing last used there at `last_use`.
async fn age_in(graph: &ProjectGraph, session: &Session, last_use: i64) -> Result<usize> {
    Ok(fading::age(last_use, &active_hours::of_session(graph, session, last_use).await?))
}
