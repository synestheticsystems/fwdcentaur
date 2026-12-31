//! Memories (`fwd_core::memories`) on one store in memory holding two projects, widgets and relay.
//! `making`: what a memory is made of, what is refused, and that it comes with its attachment.
//! `attaching`: who attaches and detaches one, off whom, and what stays of it. `reading`: what is
//! attached to an agent and to its session, in what order, a project's memories with where each
//! stands, and a memory named in a message. `at_a_start`: what an agent is given of them as its context
//! starts over. `touching`: what a touch keeps, when one is written, whose attachment it dates, and, in
//! a module of its own, the work its words name. `whole`: a memory found whole by each read of a record
//! of several components. `unreadable`: what is said of memories that cannot be read. `store_too_large`:
//! every read on a store that holds more records than SQLite takes values in one statement.

mod at_a_start;
mod attaching;
mod making;
mod reading;
mod store_too_large;
mod touching;
mod unreadable;
mod whole;

use ankurah::changes::{ChangeSet, ItemChange};
use ankurah::component::Views;
use ankurah::property::{Json, Ref};
use ankurah::{policy::DEFAULT_CONTEXT, Context, EntityId};
use ankurah_commons::property::Timestamp;
use ankurah_commons::records::Closed;
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;
use fwd_core::durable;
use fwd_core::memories::{self, Actor, Attached, NewMemory, PlacedMemory};
use fwd_core::model::*;
use fwd_core::ops::{self, MessageContext};
use fwd_core::project_graph::{InProjectView, ProjectGraph, Whose};
use fwd_core::working_set::Holder;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

// What this suite shares with others of the crate lies beside this folder, not in it.
#[path = "../common/mod.rs"]
mod common;
#[path = "../common/relation_of_a_word.rs"]
mod relation_of_a_word;

const RETRY: &str = "On version 0.24 of its library the websocket client retries reads alone";
const RETRY_WHY: &str = "a write sent again made two records in the reconnect test";

/// The own thread of the session s1, its subagent a1, and the own thread of another session.
const LEAD: &str = "claude-code:s1/main";
const SAM: &str = "claude-code:s1/a1";
const TIDE: &str = "claude-code:s2/main";

/// widgets has the person omar, lead-ines ([`LEAD`]), impl-sam ([`SAM`]) and impl-tide ([`TIDE`]);
/// in relay [`LEAD`] is lead-ines too.
struct World {
    /// The node's context, through which a test writes a record no maker of fwd's makes.
    node: Context,
    widgets: ProjectGraph,
    relay: ProjectGraph,
    omar: EntityId,
    lead: EntityId,
    lead_in_relay: EntityId,
    sam: EntityId,
    tide: EntityId,
}

async fn world() -> Result<World> {
    world_over(SqliteStorageEngine::open_in_memory().await?).await
}

/// [`world`] over `store`.
async fn world_over(store: SqliteStorageEngine) -> Result<World> {
    let ctx = durable::open(store).await?.context_async(DEFAULT_CONTEXT).await?;
    let widgets = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "widgets").await?;
    let relay = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "relay").await?;
    let omar = ops::ensure_principal(&widgets, "omar", "Omar", PrincipalKind::Human, None).await?;
    let lead = agent(&widgets, "lead-ines", AgentRole::Lead, LEAD).await?;
    let lead_in_relay = agent(&relay, "lead-ines", AgentRole::Lead, LEAD).await?;
    let sam = agent(&widgets, "impl-sam", AgentRole::Implementer, SAM).await?;
    let tide = agent(&widgets, "impl-tide", AgentRole::Implementer, TIDE).await?;
    Ok(World { node: ctx, widgets, relay, omar, lead, lead_in_relay, sam, tide })
}

/// The principal `name` of `graph`'s project, bound to `subject`.
async fn agent(graph: &ProjectGraph, name: &str, role: AgentRole, subject: &str) -> Result<EntityId> {
    ops::add_principal(graph, name, Some(role), None, None, None, Some(subject)).await
}

impl World {
    /// The agent `subject`, running a command that acts as `me` in widgets.
    async fn agent(&self, me: EntityId, subject: &str) -> Result<Actor> {
        Actor::read(&self.widgets, me, Holder::Agent(subject)).await
    }

    async fn lead(&self) -> Result<Actor> {
        self.agent(self.lead, LEAD).await
    }

    async fn sam(&self) -> Result<Actor> {
        self.agent(self.sam, SAM).await
    }

    async fn tide(&self) -> Result<Actor> {
        self.agent(self.tide, TIDE).await
    }

    async fn omar(&self) -> Result<Actor> {
        Actor::read(&self.widgets, self.omar, Holder::Principal(self.omar)).await
    }

    /// Every relation of both projects, as JSON by its id, and every memory: what a refused act must
    /// leave as it was.
    async fn written(&self) -> Result<(BTreeMap<EntityId, Value>, BTreeSet<EntityId>)> {
        let (mut relations, mut kept) = (BTreeMap::new(), BTreeSet::new());
        for graph in [&self.widgets, &self.relay] {
            for r in graph.all::<RelationView>().await? {
                relations.insert(r.id(), ops::json_of_relation(&r)?);
            }
            kept.extend(graph.all::<PlacedMemory>().await?.iter().map(id));
        }
        Ok((relations, kept))
    }
}

/// A memory `actor` writes down in `graph`'s project, whose title is `title`.
async fn memory(graph: &ProjectGraph, actor: &Actor, title: &str) -> Result<PlacedMemory> {
    Ok(memories::create(graph, actor, NewMemory { title, why: RETRY_WHY, description: "" }).await?.memory)
}

/// The attachment of `memory` to `actor` that stands once it is attached.
async fn attach(graph: &ProjectGraph, actor: &Actor, memory: &PlacedMemory) -> Result<RelationView> {
    let attached = memories::attach(graph, actor, std::slice::from_ref(memory)).await?;
    let [attachment] = &attached[..] else { panic!("one attachment: {attached:?}") };
    Ok(attachment.clone())
}

fn id(memory: &PlacedMemory) -> EntityId {
    memory.0.id()
}

/// What is attached to `actor` itself, by id, in the order it is listed.
async fn attached(w: &World, actor: &Actor) -> Result<Vec<EntityId>> {
    let read = memories::attached_to_any(&w.widgets, actor.principals()).await?;
    assert!(read.unreadable.is_empty(), "{:?}", read.unreadable);
    Ok(read.listed.iter().map(|a| id(&a.memory)).collect())
}

/// Whom `memory` is attached to by the attachments that stand, the first made first.
async fn attached_to(w: &World, memory: &PlacedMemory) -> Result<Vec<EntityId>> {
    let standing = memories::standing(&w.widgets, memory).await?;
    standing.attached.iter().map(|r| Ok(r.to_id()?)).collect()
}

/// A relation of `kind` from `memory` to `principal`, made at `created` in the project of `graph`,
/// as a write from another node leaves one, so that no order rests on a clock's resolution.
fn accepted(graph: &ProjectGraph, kind: RelationKind, memory: EntityId, principal: EntityId, created: i64) -> Relation {
    Relation {
        project: graph.project(),
        kind,
        from_id: memory,
        to_id: principal,
        status: RelationStatus::Accepted,
        created_by: Ref::new(principal),
        created,
        via: Json::new(serde_json::json!({})),
        note: None,
        position: None,
        closed_by: None,
        closed: None,
        closed_reason: None,
        last_used: None,
    }
}

/// Makes [`accepted`]'s relation.
async fn related_at(
    graph: &ProjectGraph,
    kind: RelationKind,
    memory: EntityId,
    principal: EntityId,
    created: i64,
) -> Result<()> {
    let trx = graph.begin();
    trx.create(&accepted(graph, kind, memory, principal, created)).await?;
    Ok(trx.commit().await?)
}

/// Ends `memory` with the word `outcome`, as another build may.
async fn end(graph: &ProjectGraph, memory: &PlacedMemory, outcome: &str) -> Result<()> {
    let trx = graph.begin();
    let closed =
        Closed { closed: Some(Timestamp::from_unix_millis(1)), by: None, outcome: Some(outcome.into()), reason: None };
    trx.edit(&memory.0)?.add_components(closed).await?;
    Ok(trx.commit().await?)
}

/// Whether a commit brought `changes`. A live query says that it is initialized before it gives its
/// listeners its first rows, so one that subscribes after `wait_initialized` can still be given those:
/// a change set of initial rows alone, or of none where the query found nothing.
fn from_a_commit<R: Views>(changes: &ChangeSet<R>) -> bool {
    changes.changes.iter().any(|change| !matches!(change, ItemChange::Initial { .. }))
}

/// The error `result` failed with, as text.
fn refusal<T: std::fmt::Debug>(result: Result<T>) -> String {
    format!("{:#}", result.expect_err("refused"))
}
