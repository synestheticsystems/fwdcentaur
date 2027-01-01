//! What a command of an agent does before its own work, once its project and its agent's session are
//! found: it opens the hour it runs in as an active one of the agent's session
//! (`fwd_core::active_hours`). The command line and the daemon's MCP endpoint do it where they run a
//! command as its caller (`crate::run_as_caller`), and an agent's `fwd context`, which leaves before that,
//! where it reads (`crate::agent_context::for_agent`).

use fwd_core::active_hours;
use fwd_core::project_graph::ProjectGraph;
use fwd_core::subject::Agent;

/// Opens the present hour for the session of the agent that `subject`, the subject its command carries,
/// names, whether or not a principal is bound to it. Where the hour could not be opened it gives the line
/// that says so beside the command's answer: the record is none of the command's own work, so the command
/// goes on, and the session's next one looks for the record again.
pub(crate) async fn open(graph: &ProjectGraph, subject: &str) -> Option<String> {
    let agent = Agent::read(subject)?;
    let why = active_hours::open(graph, agent.session(), fwd_core::now_ms()).await.err()?;
    Some(format!(
        "fwd: this hour could not be recorded as an active one of your session, which your next command tries again: {why}"
    ))
}
