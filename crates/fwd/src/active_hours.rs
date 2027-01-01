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
/// names, whether or not a principal is bound to it. Where that ended with an error it gives the line that
/// says so beside the command's answer: the record is none of the command's own work, so the command goes on.
/// The line claims neither that the hour is not recorded, since a commit answered with an error may have been
/// kept, nor anything of a command in another hour, which does not look for this one.
pub(crate) async fn open(graph: &ProjectGraph, subject: &str) -> Option<String> {
    let agent = Agent::read(subject)?;
    let why = active_hours::open(graph, agent.session(), fwd_core::now_ms()).await.err()?;
    let why = why.to_string().split_whitespace().collect::<Vec<_>>().join(" ");
    Some(format!(
        "fwd: this hour may not be recorded as an active one of your session; a later command in the same hour tries again if it is not: {why}"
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

#[cfg(test)]
mod tests {
    use super::*;
    use ankurah::policy::DEFAULT_CONTEXT;
    use ankurah_storage_sqlite::SqliteStorageEngine;
    use fwd_core::durable;
    use fwd_core::model::ActiveHourView;
    use std::sync::atomic::{AtomicU64, Ordering};

    /// Where the commit of the hour was answered with an error and the store kept the hour, the line does not
    /// say that the hour is not recorded.
    #[tokio::test]
    async fn the_line_is_true_of_an_hour_that_the_store_kept() -> Result<()> {
        let node = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
        let graph =
            ProjectGraph::ensure(node.context_async(DEFAULT_CONTEXT).await?, uuid::Uuid::new_v4(), "alpha").await?;
        // Another connection is up each time the gate asks, so that the commit ends with an error and is kept.
        let connections = AtomicU64::new(0);
        let gated = graph.clone().with_write_gate(move || Some(connections.fetch_add(1, Ordering::Relaxed)), || {});
        let line = open(&gated, "kite7:s1/main").await.expect("the commit was answered with an error");
        assert_eq!(graph.all::<ActiveHourView>().await?.len(), 1, "the store kept the hour");
        let said = "fwd: this hour may not be recorded as an active one of your session; a later command in the same hour tries again if it is not: ";
        assert!(line.starts_with(said), "{line}");
        Ok(())
    }
}
