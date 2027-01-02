//! A command as its `App` stands once it has joined the daemon, over a graph in memory: by whom it was called, and
//! what it says beside its answer.

pub(super) mod daemon;

use crate::{codex, App, Captured, Format, Output};
use ankurah::EntityId;
use anyhow::Result;
use fwd_core::model::{AgentRole, FormerId};
use fwd_core::ops;
use fwd_core::project::{NamedProject, Paths};
use fwd_core::project_graph::ProjectGraph;
use fwd_core::session_key::{Key, Origin};
use std::sync::Mutex;

/// The own thread of the Claude Code session `s1`, a subagent of it, and another that no principal is bound to.
pub(super) const LEAD: &str = "claude-code:s1/main";
pub(super) const HAND: &str = "claude-code:s1/a1";
pub(super) const NAMELESS: &str = "claude-code:s1/a2";

/// An agent named `name` in `graph`'s project, bound to `subject`.
pub(super) async fn agent(graph: &ProjectGraph, name: &str, subject: &str) -> Result<EntityId> {
    ops::add_principal(graph, name, Some(AgentRole::Implementer), None, None, None, Some(subject)).await
}

/// Keeps that `record` had before an id that starts with `start`.
pub(super) async fn once_called(graph: &ProjectGraph, record: EntityId, start: &str) -> Result<()> {
    let former = format!("{start}{}", &EntityId::random().to_base64()[start.len()..]);
    let trx = graph.begin();
    trx.create(&FormerId { project: graph.project(), former, record }).await?;
    trx.commit().await?;
    Ok(())
}

/// A command in `graph`'s project that acts as no one and of whom nothing is known, where `person` is whom the CLI puts
/// in the place of such a caller. Each test says of it what it knows.
pub(crate) async fn command(graph: &ProjectGraph, person: EntityId) -> Result<App> {
    let nowhere = Paths { runtime_dir: "/nonexistent/run".into(), data_dir: "/nonexistent/data".into() };
    Ok(App {
        root: nowhere.data_dir.clone(),
        paths: nowhere,
        project: NamedProject { id: uuid::Uuid::nil(), name: "alpha".into() },
        checkout: None,
        graph: graph.clone(),
        client: None,
        kept_search_index: None,
        daemon_port: None,
        page: String::new(),
        out: Output::Captured(Mutex::new(Captured::default())),
        me: person,
        me_handle: ops::handle_of(graph, person).await?,
        acting: None,
        person_stands_in: false,
        subject: None,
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
    })
}

/// [`command`], with the stamp of the agent `subject`, acting as the principal bound to it where there is one.
pub(super) async fn stamped(
    graph: &ProjectGraph,
    person: EntityId,
    subject: &str,
    bound: Option<EntityId>,
) -> Result<App> {
    let command = command(graph, person).await?;
    let acts = match bound {
        Some(principal) => acting_as(command, principal).await?,
        None => command,
    };
    Ok(App { subject: Some(subject.into()), ..acts })
}

/// A command that nothing names the caller of, where no agent of its session is bound in `graph`'s project, or outside
/// every session: it acts as `person`, who stands in.
pub(super) async fn by_the_person_who_stands_in(graph: &ProjectGraph, person: EntityId) -> Result<App> {
    Ok(App { acting: Some(person), person_stands_in: true, ..command(graph, person).await? })
}

/// `command` as it acts as `principal`, which `--as` names.
pub(super) async fn acting_as(command: App, principal: EntityId) -> Result<App> {
    let me_handle = ops::handle_of(command.graph(), principal).await?;
    Ok(App { me: principal, me_handle, acting: Some(principal), ..command })
}

/// `command` in the Claude Code session with the key `s1`, with no agent's stamp.
pub(super) fn in_the_session(command: App) -> App {
    App { session_key: Some(Key { id: "s1".into(), origin: Origin::App }), ..command }
}

/// `command` typed in the shell of the Codex thread `thread` of the session `t-quay`. It carries the thread where it is
/// [`stamped`] with it, which is where no name was given to act as.
pub(super) fn in_the_shell_of(command: App, thread: &str) -> Result<App> {
    Ok(App { codex_thread: Some(codex::ISSUER.agent("t-quay", thread)?), ..command })
}

/// What `app` said beside its answer.
pub(super) fn notes(app: &App) -> Vec<String> {
    match &app.out {
        Output::Captured(captured) => captured.lock().expect("captured output").notes.clone(),
        Output::Stdout => Vec::new(),
    }
}
