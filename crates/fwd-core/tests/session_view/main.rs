//! Reading the person's view of a session from a node (`session_view::read`), over two projects of
//! one store in memory: what it holds of a session with principals in both, each section once,
//! whichever project it is read through, what it says of a session whose agents have all retired,
//! how it hears one of them name itself again, the person it is for resolved once and strictly in
//! each project, the questions they answered, the one asked of no one that an agent of the session
//! answers first for, when a question was last touched, which section each of an agent's tasks
//! stands in, whose work the active tasks show while a task of a subagent's is on hold, what an
//! agent that retired left on hold, the reason a task is on hold for, followed as its comment is
//! edited, the task a question is about, followed through each of its changes, the records a text
//! cites named, never shown by id, and the session's active intentions, with when each was last
//! touched and what the view's live reads follow of whose words each holds, and the view of a
//! conversation no command has recorded, followed on a store too large to read whole, and of a
//! recorded one, followed through a record that gives the conversation to another session, and the
//! memories attached to the session, followed as one is attached, touched or detached, on such a
//! store too, and the counts held against the threshold, read without the view
//! (`session_view::waiting`), and the view of a session of any harness, by its full id or its key
//! alone; and that what the view shows of the session's work is what is given as active for it. How a
//! read becomes a document is tested beside it (src/session_view/tests.rs).

mod active_intentions;
mod active_work;
mod ages;
mod answers;
mod any_harness;
mod conversations;
mod hold_reasons;
mod memories;
mod principals;
mod questions;
mod tasks;
mod waiting;

use ankurah::property::{Json, PropertyAccessError, Ref};
use ankurah::{policy::DEFAULT_CONTEXT, Context, EntityId};
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;
use fwd_core::active_hours;
use fwd_core::durable;
use fwd_core::intentions;
use fwd_core::live_read::{Listening, LiveRead};
use fwd_core::model::*;
use fwd_core::ops::{self, CreateTask, MessageContext};
use fwd_core::project_graph::{ProjectGraph, ProjectGraphError};
use fwd_core::rules::Verb;
use fwd_core::session_view::{self, Document, Held, Reader};
use fwd_core::subject::Agent;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;

// What this suite shares with others of the crate lies beside this folder, not in it.
#[path = "../common/mod.rs"]
mod common;
#[path = "../common/message.rs"]
mod message;
#[path = "../common/peers.rs"]
mod peers;
#[path = "../common/relation_of_a_word.rs"]
mod relation_of_a_word;
#[path = "../common/unreadable_message.rs"]
mod unreadable_message;

const PAGE: &str = "http://127.0.0.1:4242/";

/// alpha and beta over one store in memory, each with its person `tester`; the session `s1`'s own
/// thread is `lead-sam` in both, and its subagent `a1` is `impl-sam` in alpha.
struct Two {
    /// The node's context, through which a test writes what fwd's own writes never make.
    node: Context,
    alpha: ProjectGraph,
    beta: ProjectGraph,
    tester: EntityId,
    their_tester: EntityId,
    lead: EntityId,
    their_lead: EntityId,
    subagent: EntityId,
}

async fn two() -> Result<Two> {
    two_over(SqliteStorageEngine::open_in_memory().await?).await
}

/// [`two`] over `store`.
async fn two_over(store: SqliteStorageEngine) -> Result<Two> {
    two_of(&durable::open(store).await?).await
}

/// [`two`] on the daemon's node `node`.
async fn two_of(node: &peers::SqliteNode) -> Result<Two> {
    let ctx = node.context_async(DEFAULT_CONTEXT).await?;
    let alpha = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "alpha").await?;
    let beta = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "beta").await?;
    let tester = ops::ensure_principal(&alpha, "tester", "tester", PrincipalKind::Human, None).await?;
    let their_tester = ops::ensure_principal(&beta, "tester", "tester", PrincipalKind::Human, None).await?;
    let agent = |graph: &ProjectGraph, name: &'static str, subject: &'static str| {
        let graph = graph.clone();
        async move { ops::add_principal(&graph, name, Some(AgentRole::Lead), None, None, None, Some(subject)).await }
    };
    // In beta first, so that a read that kept the order things were made in would put beta first.
    let their_lead = agent(&beta, "lead-sam", "claude-code:s1/main").await?;
    let lead = agent(&alpha, "lead-sam", "claude-code:s1/main").await?;
    let subagent = ops::add_principal(
        &alpha,
        "impl-sam",
        Some(AgentRole::Implementer),
        None,
        None,
        None,
        Some("claude-code:s1/a1"),
    )
    .await?;
    Ok(Two { node: ctx, alpha, beta, tester, their_tester, lead, their_lead, subagent })
}

impl Two {
    /// A task of alpha titled `title` that the person files, proposed or open, needing review or
    /// not, and assigns to the lead.
    async fn assigned(&self, title: &str, propose: bool, needs_review: bool) -> Result<EntityId> {
        let spec = CreateTask { title: title.into(), propose, needs_review, ..Default::default() };
        let task = ops::create_task(&self.alpha, self.tester, spec).await?;
        ops::assign(&self.alpha, self.tester, task, Some(self.lead)).await?;
        Ok(task)
    }
}

/// The view of `s1` for `reader`, read through `graph`, as JSON.
async fn view(graph: &ProjectGraph, reader: Reader<'_>) -> Result<Value> {
    let document: Document = session_view::read(graph, "s1", reader).await?.document(PAGE);
    Ok(serde_json::to_value(document)?)
}

/// Whether `error`, or what caused it, is that a field of a record could not be read, by its type.
fn is_of_a_field(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        cause.is::<PropertyAccessError>()
            || matches!(cause.downcast_ref::<ProjectGraphError>(), Some(ProjectGraphError::Property(_)))
    })
}

const HOUR: i64 = 3_600_000;

/// The agent `subject` runs a command in `graph`'s project at `at`.
async fn opens_an_hour(graph: &ProjectGraph, subject: &str, at: i64) -> Result<()> {
    let agent = Agent::read(subject).expect("an agent's subject");
    Ok(active_hours::open(graph, agent.session(), at).await?)
}

fn asking(to: EntityId) -> MessageContext {
    MessageContext { to: Some(to.to_base64()), ..Default::default() }
}

/// The tags of `row` less the one that says when it was last touched, which is the last of them
/// and the only one with a time.
fn tags_but_touched(row: &Value) -> Value {
    let mut tags = row["tags"].as_array().cloned().unwrap_or_default();
    let touched = tags.pop().unwrap_or(Value::Null);
    assert!(touched["text"] == session_view::TOUCHED && touched["at"].is_string(), "{row}");
    assert!(tags.iter().all(|tag| tag["at"].is_null()), "{row}");
    json!(tags)
}

/// The section `kind` of the document, null where it has none.
fn section<'a>(json: &'a Value, kind: &str) -> &'a Value {
    let mut of_kind = json["sections"].as_array().into_iter().flatten().filter(|s| s["section"] == kind);
    of_kind.next().unwrap_or(&Value::Null)
}

/// The rows of the section `kind`, which is not divided by agent.
fn rows<'a>(json: &'a Value, kind: &str) -> Vec<&'a Value> {
    let section = section(json, kind);
    assert!(section["agents"].as_array().is_none_or(Vec::is_empty), "{kind} is divided by agent: {json}");
    section["records"].as_array().into_iter().flatten().collect()
}

/// The live read, of those a view opens, of the principals of the project named `project` that are
/// bound to the session's agents; fails the test where the view opens none.
fn principals_read(reads: &BTreeSet<LiveRead>, project: &str) -> LiveRead {
    let of_project =
        |read: &&LiveRead| matches!(read, LiveRead::SessionPrincipals { project: p, .. } if p.name == project);
    let read = reads.iter().find(of_project);
    read.unwrap_or_else(|| panic!("the view does not listen to the session's principals: {reads:?}")).clone()
}

/// How long a test waits for a live read to call before it fails as one that never came.
const NEVER: Duration = Duration::from_secs(60);

/// A view's live reads, opened as a follower opens them, each saying which it is when it calls.
struct Following {
    listening: Vec<(LiveRead, Listening)>,
    calls: mpsc::UnboundedReceiver<LiveRead>,
    heard: BTreeMap<LiveRead, usize>,
}

impl Following {
    fn open(graph: &ProjectGraph, reads: BTreeSet<LiveRead>) -> Result<Following> {
        let (tx, calls) = mpsc::unbounded_channel();
        let mut listening = Vec::new();
        for read in reads {
            let (tx, which) = (tx.clone(), read.clone());
            let call = Arc::new(move |()| {
                let _ = tx.send(which.clone());
            });
            listening.push((read.clone(), read.listen(graph, call)?));
        }
        Ok(Following { listening, calls, heard: BTreeMap::new() })
    }

    /// Returns once `read` has called `times` times in all, its first results the first; fails the
    /// test when a minute passes first, or where a read's query failed ([`Following::next`]). The
    /// minute only detects a call that never comes: what orders the test is the call itself.
    async fn until(&mut self, read: &LiveRead, times: usize) {
        while self.heard.get(read).copied().unwrap_or(0) < times {
            if self.next().await.is_none() {
                panic!("{read:?} did not call {times} times within {}s", NEVER.as_secs());
            }
        }
    }

    /// The next call of any read, naming the read, or none when a minute passes first; fails the
    /// test where a read's query failed, which Ankurah gives up on without a call.
    async fn next(&mut self) -> Option<LiveRead> {
        let call = tokio::time::timeout(NEVER, self.calls.recv()).await;
        for (read, listening) in &self.listening {
            assert_eq!(listening.failure(), None, "{read:?}");
        }
        let read = call.ok()?.expect("the live reads stay open while the test runs");
        *self.heard.entry(read.clone()).or_default() += 1;
        Some(read)
    }
}

/// The live reads of `held`, opened as a follower that has just read it opens them, each past its
/// first results, so that the next call is a change's.
async fn follow(graph: &ProjectGraph, held: &Held) -> Result<Following> {
    let reads = held.live_reads();
    let mut following = Following::open(graph, reads.clone())?;
    for read in &reads {
        following.until(read, 1).await;
    }
    Ok(following)
}
