//! `fwd memory` run for an agent that no principal is bound to, as an MCP endpoint runs a command for a
//! caller that has written nothing yet: it acts as no one, and in the place of whom it acts as stands an id
//! no principal has.

use super::*;
use crate::{Captured, Format, Output};
use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::EntityId;
use ankurah_storage_sqlite::SqliteStorageEngine;
use fwd_core::durable;
use fwd_core::model::{AgentRole, RelationView};
use fwd_core::project::{NamedProject, Paths};
use fwd_core::project_graph::ProjectGraph;
use fwd_core::working_set::Holder;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use uuid::Uuid;

/// The own thread of a session, to which a principal is bound.
const TIDE: &str = "codex:s2/s2";
/// Two agents no principal is bound to: a subagent of [`TIDE`]'s session, and the own thread of a session
/// none of whose agents has a principal.
const SUBAGENT: &str = "codex:s2/a1";
const ALONE: &str = "codex:s1/s1";

/// A project in which [`TIDE`] has written one memory down, which is attached to it, and that memory's id.
async fn project_with_a_memory_of_tide() -> Result<(ProjectGraph, String)> {
    let node = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
    let graph = ProjectGraph::ensure(node.context_async(DEFAULT_CONTEXT).await?, Uuid::new_v4(), "widgets").await?;
    let role = Some(AgentRole::Implementer);
    let tide = ops::add_principal(&graph, "impl-tide", role, None, None, None, Some(TIDE)).await?;
    let writer = Actor::read(&graph, tide, Holder::Agent(TIDE)).await?;
    let new = NewMemory { title: "The relay drops a late ack", why: "one was lost", description: "" };
    let id = memories::create(&graph, &writer, new).await?.memory.0.id().to_base64();
    Ok((graph, id))
}

/// What an endpoint runs a command of `reader`'s with in `graph`'s project.
fn app_of(graph: &ProjectGraph, reader: &str) -> App {
    let nowhere = PathBuf::from("/nowhere");
    App {
        paths: Paths { runtime_dir: nowhere.clone(), data_dir: nowhere.clone() },
        root: nowhere,
        project: NamedProject { id: Uuid::new_v4(), name: "widgets".into() },
        checkout: None,
        graph: graph.clone(),
        client: None,
        kept_search_index: None,
        daemon_port: None,
        page: String::new(),
        out: Output::Captured(Default::default()),
        me: EntityId::random(),
        me_handle: String::new(),
        acting: None,
        person_stands_in: false,
        subject: Some(reader.into()),
        made_by_first_write: false,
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
    }
}

/// The one value `command` answers `reader` with.
async fn answered(graph: &ProjectGraph, reader: &str, command: MemoryCommand) -> Result<Value> {
    let app = app_of(graph, reader);
    memory(&app, command).await?;
    let Output::Captured(captured) = app.out else { unreachable!("captured above") };
    let Captured { mut values, .. } = captured.into_inner().expect("no holder of it panicked");
    assert_eq!(values.len(), 1, "a command answers with one value: {values:?}");
    Ok(values.remove(0))
}

/// The id of each memory of the list `answer`, and whether it is said to be attached to the reader.
fn rows(answer: &Value) -> Vec<(&str, bool)> {
    let listed = answer.as_array().expect("a list");
    listed.iter().map(|m| (text(m, "id"), attached_to_you(m))).collect()
}

fn text<'v>(memory: &'v Value, field: &str) -> &'v str {
    memory[field].as_str().unwrap_or_else(|| panic!("no text `{field}` in {memory}"))
}

fn attached_to_you(memory: &Value) -> bool {
    memory["attached_to_you"].as_bool().unwrap_or_else(|| panic!("not said whether it is attached: {memory}"))
}

/// Neither has a memory of its own. A session's are those of every agent of it, so the subagent's holds the
/// one of the session's own thread, and that of the agent alone in its session holds none. The project's are
/// listed to both and one is shown, and each time the memory is said not to be attached to the reader: what
/// is attached to another agent of a session is not attached to this one.
#[tokio::test]
async fn an_agent_no_principal_is_bound_to_is_answered_every_read_with_no_memory_as_its_own() -> Result<()> {
    let (graph, id) = project_with_a_memory_of_tide().await?;
    let tides = vec![(id.as_str(), false)];
    for (reader, of_its_session) in [(SUBAGENT, tides.clone()), (ALONE, vec![])] {
        let own = answered(&graph, reader, MemoryCommand::List { session: false, all: false }).await?;
        assert_eq!(rows(&own), [], "{reader}'s own memories");
        let session = answered(&graph, reader, MemoryCommand::List { session: true, all: false }).await?;
        assert_eq!(rows(&session), of_its_session, "the memories of {reader}'s session");
        let project = answered(&graph, reader, MemoryCommand::List { session: false, all: true }).await?;
        assert_eq!(rows(&project), tides, "the project's memories, as {reader} reads them");

        let shown = answered(&graph, reader, MemoryCommand::Show { id: id.clone() }).await?;
        assert_eq!((text(&shown, "id"), attached_to_you(&shown)), (&*id, false), "the memory shown to {reader}");
        assert_eq!(shown["guidance"], print::GUIDANCE, "what {reader} is told of a memory that is not its own");
    }
    Ok(())
}

/// Every relation of `graph`'s project as JSON by its id, and the id of every memory: what a refused write
/// must leave as it was.
async fn written(graph: &ProjectGraph) -> Result<(BTreeMap<EntityId, Value>, BTreeSet<EntityId>)> {
    let mut relations = BTreeMap::new();
    for r in graph.all::<RelationView>().await? {
        relations.insert(r.id(), ops::json_of_relation(&r)?);
    }
    Ok((relations, graph.all::<PlacedMemory>().await?.iter().map(|m| m.0.id()).collect()))
}

/// What a command writes is attributed to the principal it acts as, so each of the four that write is
/// refused where there is no record of one, before it writes anything.
#[tokio::test]
async fn an_agent_no_principal_is_bound_to_is_refused_every_write_and_nothing_is_written() -> Result<()> {
    let (graph, id) = project_with_a_memory_of_tide().await?;
    let before = written(&graph).await?;
    let ids = || vec![id.clone()];
    for reader in [SUBAGENT, ALONE] {
        let writes = [
            MemoryCommand::Create { title: "A lesson".into(), why: "a reason".into(), description: String::new() },
            MemoryCommand::Attach { ids: ids() },
            MemoryCommand::Touch { occasion: "the relay's test".into(), ids: ids() },
            MemoryCommand::Detach { reason: "merged".into(), from: vec![], ids: ids() },
        ];
        for write in writes {
            let (app, what) = (app_of(&graph, reader), format!("{write:?} as {reader}"));
            let refused = memory(&app, write).await.expect_err(&what);
            let no_such_principal = format!("Entity not found: {:?}", app.me);
            assert_eq!(format!("{refused:#}"), no_such_principal, "the refusal of {what}");
            assert_eq!(written(&graph).await?, before, "{what} left the records as they were");
        }
    }
    Ok(())
}
