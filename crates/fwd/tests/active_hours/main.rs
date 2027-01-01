//! The active hours of a session as `fwd` opens them, through the CLI against a scratch daemon of the
//! test's own, in a project that the person `tester` made. `opened`: which commands of an agent open the
//! hour they run in. `not_opened`: which commands open none, and what an hour that could not be opened
//! costs a command. `past`: the command that writes the hours from before any was opened. What the daemon's
//! MCP endpoint opens for a Codex thread is in tests/mcp.rs.

mod not_opened;
mod opened;
mod past;

#[path = "../common/checkout.rs"]
mod checkout;
#[path = "../common/clock.rs"]
mod clock;
#[path = "../../../fwd-core/tests/common/message.rs"]
mod message;

use ankurah::property::Json;
use ankurah::{EntityId, View};
use anyhow::{anyhow, Result};
use checkout::Checkout;
use clock::early_in_an_hour;
use fwd_core::model::{ActiveHour, ActiveHourView, MessageRouting};
use fwd_core::project_graph::ProjectGraph;
use serde_json::json;
use std::process::{Command, Output, Stdio};

/// A command as an agent runs it: with the ids of its session's conversation and of the agent in it, which
/// the fwd plugin stamps a command with.
fn stamped(mut command: Command, session: &str, agent: &str) -> Command {
    command.env("FWD_CLAUDE_SESSION", session).env("FWD_CLAUDE_AGENT", agent);
    command
}

/// The subject of the agent `agent` of the Claude Code session whose key is `session`, as its principal holds
/// it.
fn bound_to(session: &str, agent: &str) -> String {
    format!("claude-code:{session}/{agent}")
}

/// What `command` printed and said, which must succeed.
fn succeeded(mut command: Command) -> Result<Output> {
    let out = command.stdin(Stdio::null()).output()?;
    match out.status.success() {
        true => Ok(out),
        false => Err(anyhow!("{command:?} failed: {}", String::from_utf8_lossy(&out.stderr))),
    }
}

/// A question to the project that `by` asked two hours ago, in an hour that no record says was active.
async fn asked_two_hours_ago(graph: &ProjectGraph, by: EntityId) -> Result<()> {
    let (placement, said, made, routing) =
        message::by_hand(graph.project(), by, fwd_core::now_ms() - 7_200_000, "Is the retry capped?");
    let trx = graph.begin();
    let asking = MessageRouting { context: Json::new(json!({"asks": "project"})), ..routing };
    trx.create(&(placement, said, made, asking)).await?;
    trx.commit().await?;
    Ok(())
}

/// The session of each active hour the project holds, in order, one for each record, each of which must be
/// of the hour this runs in.
async fn sessions_at_work(project: &Checkout) -> Result<Vec<String>> {
    let this_hour = fwd_core::now_ms().div_euclid(3_600_000) * 3_600_000;
    let client = project.client().await?;
    let mut sessions = Vec::new();
    for view in client.graph.all::<ActiveHourView>().await? {
        let ActiveHour { session, hour, .. } = view.to_model()?;
        assert_eq!(hour, this_hour, "{session}");
        sessions.push(session);
    }
    sessions.sort();
    Ok(sessions)
}
