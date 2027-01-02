//! `fwd memory` run for an agent that no principal is bound to, as an MCP endpoint runs a command for a
//! caller that has written nothing yet: it acts as no one, and in the place of whom it acts as stands an id
//! no principal has.

use super::*;
use crate::{Captured, Format, Output};
use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::EntityId;
use ankurah_storage_sqlite::SqliteStorageEngine;
use fwd_core::durable;
use fwd_core::model::AgentRole;
use fwd_core::project::{NamedProject, Paths};
use fwd_core::project_graph::ProjectGraph;
use fwd_core::working_set::Holder;
use serde_json::{json, Value};
use uuid::Uuid;

/// The own threads of two sessions: no principal is bound to the first, and one is to the second.
const UNBOUND: &str = "codex:s1/s1";
const TIDE: &str = "codex:s2/s2";

/// What `command` answers [`UNBOUND`] in `graph`'s project.
async fn answered(graph: &ProjectGraph, command: MemoryCommand) -> Result<Captured> {
    let nowhere = std::path::PathBuf::from("/nowhere");
    let app = App {
        paths: Paths { runtime_dir: nowhere.clone(), data_dir: nowhere.clone() },
        root: nowhere,
        project: NamedProject { id: Uuid::new_v4(), name: "widgets".into() },
        checkout: None,
        graph: graph.clone(),
        client: None,
        daemon_port: None,
        page: String::new(),
        out: Output::Captured(Default::default()),
        me: EntityId::random(),
        me_handle: String::new(),
        acting: None,
        subject: Some(UNBOUND.into()),
        codex_thread: None,
        session_key: None,
        typed_as: None,
        scope: None,
        scope_typed: false,
        several: None,
        format: Format::Json,
        project_flag_if_needed: String::new(),
        placed_in: None,
        typed: Vec::new(),
        moving: None,
    };
    memory(&app, command).await?;
    match app.out {
        Output::Captured(captured) => Ok(captured.into_inner().expect("no holder of it panicked")),
        Output::Stdout => unreachable!("captured above"),
    }
}

/// It holds no memory, and nor does its session; the project's are listed to it and one is shown, each as
/// not attached to it; and it attaches none.
#[tokio::test]
async fn an_agent_no_principal_is_bound_to_is_answered_every_read_and_runs_no_act() -> Result<()> {
    let node = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
    let graph = ProjectGraph::ensure(node.context_async(DEFAULT_CONTEXT).await?, Uuid::new_v4(), "widgets").await?;
    let role = Some(AgentRole::Implementer);
    let tide = ops::add_principal(&graph, "impl-tide", role, None, None, None, Some(TIDE)).await?;
    let writer = Actor::read(&graph, tide, Holder::Agent(TIDE)).await?;
    let new = NewMemory { title: "The relay drops a late ack", why: "one was lost", description: "" };
    let id = memories::create(&graph, &writer, new).await?.memory.0.id().to_base64();

    for session in [false, true] {
        let own = answered(&graph, MemoryCommand::List { session, all: false }).await?;
        assert_eq!(own.values, [json!([])], "session: {session}");
    }
    let project = answered(&graph, MemoryCommand::List { session: false, all: true }).await?;
    let [Value::Array(listed)] = &project.values[..] else { panic!("one list: {project:?}") };
    let shown = answered(&graph, MemoryCommand::Show { id: id.clone() }).await?;
    for memory in [&listed[..], &shown.values[..]] {
        let said: Vec<_> = memory.iter().map(|m| (&m["id"], &m["attached_to_you"])).collect();
        assert_eq!(said, [(&json!(id), &json!(false))]);
    }

    assert!(answered(&graph, MemoryCommand::Attach { ids: vec![id] }).await.is_err(), "no one attaches nothing");
    Ok(())
}
