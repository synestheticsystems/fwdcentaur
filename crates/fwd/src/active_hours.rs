//! What a command of an agent does before its own work, once its project and its agent's session are
//! found: it opens the hour it runs in as an active one of the agent's session
//! (`fwd_core::active_hours`). The command line and the daemon's MCP endpoint do it where they run a
//! command as its caller (`crate::run_as_caller`), and an agent's `fwd context`, which leaves before that,
//! where it reads (`crate::agent_context::for_agent`). The hours from before any was opened are written
//! by a command of their own, `fwd admin record-past-hours`.

use crate::{App, Format};
use anyhow::Result;
use fwd_core::active_hours;
use fwd_core::active_hours::past::{self, Recorded};
use fwd_core::project_graph::ProjectGraph;
use fwd_core::subject::Agent;
use serde_json::{json, Value};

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

/// `fwd admin record-past-hours`: writes the hours of the past that the project's records show, and prints
/// what the project holds of them then.
pub(crate) async fn record_past(app: &App) -> Result<()> {
    let recorded = past::record(app.graph()).await?;
    match app.format {
        Format::Text => {
            println!("{}", past_text(&recorded));
            Ok(())
        }
        _ => app.print(past_json(&recorded)),
    }
}

fn written(recorded: &Recorded) -> usize {
    recorded.sessions.values().map(|hours| hours.written).sum()
}

fn past_json(recorded: &Recorded) -> Value {
    let of_sessions = recorded.sessions.iter().map(
        |(session, hours)| json!({ "session": session.to_string(), "written": hours.written, "held": hours.held }),
    );
    json!({
        "written": written(recorded),
        "sessions": of_sessions.collect::<Vec<_>>(),
        "left_out": { "principals": recorded.left_out.principals, "hours": recorded.left_out.hours },
    })
}

fn past_text(recorded: &Recorded) -> String {
    let held: usize = recorded.sessions.values().map(|hours| hours.held).sum();
    let mut lines = vec![format!(
        "Past hours written now: {}. Past hours the project holds: {held}, by session{}",
        written(recorded),
        if recorded.sessions.is_empty() { ": none." } else { ":" }
    )];
    lines.extend(
        recorded
            .sessions
            .iter()
            .map(|(session, hours)| format!("  {session}: {} now, {} held", hours.written, hours.held)),
    );
    if recorded.left_out.principals > 0 {
        lines.push(format!(
            "Left out, since their conversation is recorded for more than one session and fwd does not guess which it belongs to: principals {}, hours {}.",
            recorded.left_out.principals, recorded.left_out.hours
        ));
    }
    lines.join("\n")
}
