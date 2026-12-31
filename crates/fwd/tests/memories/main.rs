//! `fwd memory` through the CLI, against a scratch daemon of the test's own that hosts two projects,
//! widgets and relay, made by the person `tester`, with the agents of two sessions. `lists`: what each
//! list holds, and for whom. `standing`: what is said of a memory that is not the reader's or has ended,
//! before the memory itself. `unreadable`: what is said of memories that cannot be read, and which of
//! them can be let go. `acts`: how a command names the memories and the principals it is for, what a
//! touch that is not written answers, and that reading a memory touches nothing. `at_a_start`: what
//! `fwd context` gives an agent of its memories. `nudge`: when an agent is asked to go through its
//! session's.

mod acts;
mod at_a_start;
mod lists;
mod nudge;
mod standing;
mod unreadable;

#[path = "../../../fwd-core/tests/common/relation_of_a_word.rs"]
mod relation_of_a_word;

use ankurah::EntityId;
use ankurah_commons::property::Timestamp;
use ankurah_commons::records::Closed;
use anyhow::{anyhow, Result};
use fwd_core::daemon::{self, Autostart, Client};
use fwd_core::memories::PlacedMemory;
use fwd_core::project::{NamedProject, Paths};
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// The session whose own thread is lead-ines and whose subagent `a1` is impl-sam, and the session
/// whose own thread is impl-tide.
const S1: &str = "0b5e55ed-1d1e-4c0a-9d2e-5ca1ab1e0003";
const S2: &str = "0b5e55ed-1d1e-4c0a-9d2e-5ca1ab1e0004";
const LEAD: Agent = Some((S1, "main"));
const SAM: Agent = Some((S1, "a1"));
const TIDE: Agent = Some((S2, "main"));

const RETRY: &str = "On version 0.24 of its library the websocket client retries reads alone";
const BACKOFF: &str = "The backoff has a cap of thirty seconds";
const WHY: &str = "a write sent again made two records in the reconnect test";
const GUIDANCE: &str = "it holds where it was learned, so check that it fits before you rely on it";
const GUIDANCE_FOR_LIST: &str =
    "A memory that is not attached to you holds where it was learned, so check that it fits before you rely on it.";

/// The session and the agent the fwd plugin stamps a command with; none for a person's.
type Agent = Option<(&'static str, &'static str)>;

/// A scratch folder holding a daemon's runtime and data folders and a folder of each project.
struct Scratch {
    dir: tempfile::TempDir,
    widgets: PathBuf,
    relay: PathBuf,
}

impl Scratch {
    fn new() -> Result<Scratch> {
        let dir = tempfile::tempdir()?;
        let (widgets, relay) = (dir.path().join("widgets"), dir.path().join("relay"));
        std::fs::create_dir_all(&widgets)?;
        std::fs::create_dir_all(&relay)?;
        let s = Scratch { dir, widgets, relay };
        s.json(&s.widgets, None, &["init", "--name", "widgets", "--handle", "tester"])?;
        s.json(&s.relay, None, &["init", "--name", "relay", "--handle", "tester"])?;
        for (agent, name, role) in
            [(LEAD, "lead-ines", "lead"), (SAM, "impl-sam", "implementer"), (TIDE, "impl-tide", "implementer")]
        {
            s.json(&s.widgets, agent, &["principal", "add", name, "--role", role])?;
        }
        Ok(s)
    }

    /// `fwd <args>` in `dir`, reaching this scratch daemon only, with the variables `env` and no other
    /// that says who runs it, given `stdin`.
    fn run_with(&self, dir: &Path, env: &[(&str, &str)], args: &[&str], stdin: &str) -> Result<Output> {
        let mut command = Command::new(env!("CARGO_BIN_EXE_fwd"));
        command
            .current_dir(dir)
            .env("FWD_RUNTIME_DIR", self.dir.path().join("run"))
            .env("FWD_DATA_DIR", self.dir.path().join("data"))
            .env("FWD_DEV_RUNNER_DIR", self.dir.path().join("dev-runner"));
        for name in [
            "FWD_PROJECT",
            "FWD_AS",
            "FWD_SCOPE",
            "FWD_DAEMON_BIN",
            "FWD_HANDLE",
            "FWD_CLAUDE_SESSION",
            "FWD_CLAUDE_AGENT",
            "FWD_CLAUDE_APP_SESSION",
            "CLAUDE_CODE_SESSION_ID",
            "CLAUDE_CODE_HOST_SESSION_ID",
        ] {
            command.env_remove(name);
        }
        let mut child = command
            .envs(env.iter().copied())
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        child.stdin.take().ok_or_else(|| anyhow!("no stdin"))?.write_all(stdin.as_bytes())?;
        Ok(child.wait_with_output()?)
    }

    /// `fwd <args>` in `dir` as `agent`, or as the person.
    fn run(&self, dir: &Path, agent: Agent, args: &[&str]) -> Result<Output> {
        let env: Vec<(&str, &str)> = agent
            .map(|(session, agent)| [("FWD_CLAUDE_SESSION", session), ("FWD_CLAUDE_AGENT", agent)])
            .into_iter()
            .flatten()
            .collect();
        self.run_with(dir, &env, args, "")
    }

    /// What `fwd <args>` answers as JSON, which must succeed.
    fn json(&self, dir: &Path, agent: Agent, args: &[&str]) -> Result<Value> {
        let out = self.run(dir, agent, &[&["--format", "json"], args].concat())?;
        if !out.status.success() {
            return Err(anyhow!("`fwd {}` failed: {}", args.join(" "), String::from_utf8_lossy(&out.stderr)));
        }
        Ok(serde_json::from_slice(&out.stdout)?)
    }

    /// What `fwd <args>` in widgets answers for people, which must succeed.
    fn text(&self, agent: Agent, args: &[&str]) -> Result<String> {
        let out = self.run(&self.widgets, agent, &[&["--format", "text"], args].concat())?;
        if !out.status.success() {
            return Err(anyhow!("`fwd {}` failed: {}", args.join(" "), String::from_utf8_lossy(&out.stderr)));
        }
        Ok(String::from_utf8(out.stdout)?)
    }

    /// What `fwd <args>` in widgets says on standard error, which must fail.
    fn refused(&self, agent: Agent, args: &[&str]) -> Result<String> {
        let out = self.run(&self.widgets, agent, args)?;
        assert!(!out.status.success(), "`fwd {}` ran", args.join(" "));
        Ok(String::from_utf8_lossy(&out.stderr).into_owned())
    }

    /// The id of the memory `agent` writes down in widgets.
    fn memory(&self, agent: Agent, title: &str) -> Result<String> {
        let made = self.json(&self.widgets, agent, &["memory", "create", title, "--why", WHY])?;
        Ok(made["record"]["id"].as_str().ok_or_else(|| anyhow!("no id under record in {made}"))?.to_string())
    }

    /// The ids `fwd memory list` gives `agent` in widgets, with `flags`.
    fn listed(&self, agent: Agent, flags: &[&str]) -> Result<Vec<String>> {
        let list = self.json(&self.widgets, agent, &[&["memory", "list"], flags].concat())?;
        Ok(list.as_array().into_iter().flatten().filter_map(|m| m["id"].as_str()).map(String::from).collect())
    }

    /// Ends the memory `id` as `closed` says, which no command does.
    async fn end(&self, id: &str, closed: Closed) -> Result<()> {
        let client = self.client().await?;
        let (placement, _): PlacedMemory = client.graph.get(entity(id)?).await?;
        let trx = client.graph.begin();
        trx.edit(&placement)?.add_components(closed).await?;
        trx.commit().await?;
        Ok(())
    }

    /// A client of widgets, for what the CLI cannot write: a value a later build may store.
    async fn client(&self) -> Result<Client> {
        let shown = self.json(&self.widgets, None, &["project", "show"])?;
        let project = NamedProject {
            id: shown["id"].as_str().ok_or_else(|| anyhow!("no id in {shown}"))?.parse()?,
            name: shown["name"].as_str().unwrap_or_default().to_string(),
        };
        let paths = Paths { runtime_dir: self.dir.path().join("run"), data_dir: self.dir.path().join("data") };
        daemon::ensure_daemon(&paths, &project, Autostart::Never).await
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = self.run(self.dir.path(), None, &["daemon", "stop"]);
    }
}

/// The id a command printed as `id`.
fn entity(id: &str) -> Result<EntityId> {
    id.parse().map_err(|e| anyhow!("{id} is no id: {e:?}"))
}

/// The first characters of `id`, as fwd prints one.
fn short(id: &str) -> &str {
    &id[..8]
}

/// Waits for the next hour of the clock where this one ends within a minute, so that what a test touches
/// twice it touches in one, and what it wrote down is of the day that [`today`] gives after it.
fn early_in_an_hour() {
    let left = 3_600_000 - fwd_core::now_ms().rem_euclid(3_600_000);
    if left < 60_000 {
        std::thread::sleep(std::time::Duration::from_millis(left as u64));
    }
}

/// Today, as fwd dates what was made now.
fn today() -> String {
    fwd_core::decision_log::date(fwd_core::now_ms())
}
