//! What is active for whoever asks (`working_set::active`), over two projects of one store in memory: for
//! which callers it is read, and as whose it gives what they hold (`callers`); what of all they hold is
//! active (`held`); what a session waits on the person for (`waited_for`); and the scopes the active tasks
//! are worked in (`scopes`). That it agrees with the person's view of the session is tested beside the
//! view (tests/session_view/active_work.rs).

mod callers;
mod held;
mod scopes;
mod waited_for;

// What this suite shares with others of the crate lies beside this folder, not in it.
#[path = "../common/relation_of_a_word.rs"]
mod relation_of_a_word;
#[path = "../common/two.rs"]
mod two;
#[path = "../common/untitled.rs"]
mod untitled;

use ankurah::EntityId;
use anyhow::Result;
use fwd_core::intentions;
use fwd_core::model::*;
use fwd_core::ops::{self, CreateDecision, CreateTask, MessageContext};
use fwd_core::project_graph::ProjectGraph;
use fwd_core::rules::Verb;
use fwd_core::subject::{Issuer, Session};
use fwd_core::working_set::active::{self, ActiveFor, ActiveKind, ActiveRecord, ActiveWork, HowActive};
use serde_json::json;
use std::collections::BTreeSet;
use two::two;

/// The own thread of the Claude Code session `s1`, and a subagent of it.
const LEAD: &str = "claude-code:s1/main";
const SUBAGENT: &str = "claude-code:s1/a1";

/// The Claude Code session with the key `key`.
fn session(key: &str) -> Session {
    Issuer::new("claude-code").session(key)
}

/// An agent named `name` in `graph`'s project, bound to `subject`.
async fn agent(graph: &ProjectGraph, name: &str, subject: &str) -> Result<EntityId> {
    ops::add_principal(graph, name, Some(AgentRole::Implementer), None, None, None, Some(subject)).await
}

/// An open task titled `title` that `by` files, assigned to no one.
async fn filed(graph: &ProjectGraph, by: EntityId, title: &str) -> Result<EntityId> {
    ops::create_task(graph, by, CreateTask { title: title.into(), ..Default::default() }).await
}

/// An open task titled `title`, assigned to `to`, who files it.
async fn assigned(graph: &ProjectGraph, to: EntityId, title: &str) -> Result<EntityId> {
    let task = filed(graph, to, title).await?;
    ops::assign(graph, to, task, Some(to)).await?;
    Ok(task)
}

/// A task titled `title` in progress, which `by` files and starts.
async fn started(graph: &ProjectGraph, by: EntityId, title: &str) -> Result<EntityId> {
    let task = filed(graph, by, title).await?;
    ops::start(graph, by, task, None).await?;
    Ok(task)
}

/// An open question that `by` asks `to`.
async fn asked(graph: &ProjectGraph, by: EntityId, to: EntityId, text: &str) -> Result<EntityId> {
    let asking = MessageContext { to: Some(to.to_base64()), ..Default::default() };
    ops::post_message(graph, by, text, MessagePriority::Next, asking).await
}

/// An open intention titled `title` that `holder` writes down and is assigned.
async fn intention(graph: &ProjectGraph, holder: EntityId, title: &str) -> Result<EntityId> {
    let made = intentions::create(graph, holder, title, String::new(), None).await?;
    intentions::assign(graph, holder, &made, holder).await?;
    Ok(made.0.id())
}

/// A decision titled `title` that `by` proposes.
async fn proposed(graph: &ProjectGraph, by: EntityId, title: &str) -> Result<EntityId> {
    ops::create_decision(graph, by, CreateDecision { title: title.into(), propose: true, ..Default::default() }).await
}

/// What is active for `whose`, a caller some principal is known of.
async fn read(graph: &ProjectGraph, whose: ActiveFor<'_>) -> Result<ActiveWork> {
    Ok(active::read(graph, whose).await?.expect("a principal is known of the caller"))
}

/// [`read`], where everything reads: the records alone.
async fn records(graph: &ProjectGraph, whose: ActiveFor<'_>) -> Result<Vec<ActiveRecord>> {
    let active = read(graph, whose).await?;
    assert_eq!(active.unreadable, BTreeSet::new());
    Ok(active.records)
}

fn callers(id: EntityId, kind: ActiveKind) -> ActiveRecord {
    ActiveRecord { id, kind, how: HowActive::HeldByCaller }
}

fn held_by(handle: &str, id: EntityId, kind: ActiveKind) -> ActiveRecord {
    ActiveRecord { id, kind, how: HowActive::HeldByAgent { handle: handle.into() } }
}

fn waited_for(id: EntityId, kind: ActiveKind) -> ActiveRecord {
    ActiveRecord { id, kind, how: HowActive::WaitsOnThePerson }
}

/// Makes `task` depend on `on`, as `by` links it.
async fn depends(graph: &ProjectGraph, by: EntityId, task: EntityId, on: EntityId) -> Result<()> {
    ops::link(graph, by, RelationKind::DependsOn, task, on, None, false, json!({})).await?;
    Ok(())
}
