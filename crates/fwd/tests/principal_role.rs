//! An agent that holds no role, through the CLI against a scratch daemon of the test's own
//! (docs/design/cli.md, "Global flags"): it reads as any principal does, a command that writes
//! work into the project is refused with the command that selects a role and writes nothing, and
//! once it has selected one what it writes is in the graph under its handle. An agent names itself
//! with a role, so no command makes one without: a graph holds one from before the fixed roles,
//! its role never selected or stored as a word outside the set, and each test writes one through
//! a client.

use ankurah::policy::DEFAULT_CONTEXT;
use anyhow::{anyhow, Result};
use fwd_core::anchoring::git;
use fwd_core::daemon::{self, Autostart, Client};
use fwd_core::model::{PrincipalKind, PrincipalView};
use fwd_core::ops;
use fwd_core::project::{NamedProject, Paths};
use serde_json::Value;
use std::path::PathBuf;
use std::process::{Command, Output};

/// A scratch folder holding the daemon's runtime and data folders and a checkout of a new project,
/// which the person `tester` made. The daemon is stopped when the test ends.
struct Scratch {
    dir: tempfile::TempDir,
    root: PathBuf,
}

impl Scratch {
    fn new() -> Result<Scratch> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("app");
        std::fs::create_dir_all(&root)?;
        git(&root, &["init", "-q", "-b", "main"])?;
        git(&root, &["remote", "add", "origin", "git@example.com:t/roles.git"])?;
        let scratch = Scratch { dir, root };
        scratch.json(&["init", "--name", "roles", "--handle", "tester"])?;
        Ok(scratch)
    }

    /// `fwd --format json <args>` in the checkout, reaching this scratch daemon only, with none of
    /// the caller's settings that would choose another project, principal, agent or session.
    fn fwd(&self, args: &[&str]) -> Result<Output> {
        let mut command = Command::new(env!("CARGO_BIN_EXE_fwd"));
        command
            .current_dir(&self.root)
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
        Ok(command.args(["--format", "json"]).args(args).output()?)
    }

    /// The JSON `fwd <args>` prints, which must succeed.
    fn json(&self, args: &[&str]) -> Result<Value> {
        let out = self.fwd(args)?;
        if !out.status.success() {
            return Err(anyhow!("fwd {} failed: {}", args.join(" "), String::from_utf8_lossy(&out.stderr)));
        }
        Ok(serde_json::from_slice(&out.stdout)?)
    }

    /// The standard error of `fwd <args>`, which must fail.
    fn refusal(&self, args: &[&str]) -> Result<String> {
        let out = self.fwd(args)?;
        if out.status.success() {
            return Err(anyhow!("fwd {} succeeded: {}", args.join(" "), String::from_utf8_lossy(&out.stdout)));
        }
        Ok(String::from_utf8(out.stderr)?)
    }

    /// A client of the project, holding its graph, for what no command makes.
    async fn client(&self) -> Result<Client> {
        let shown = self.json(&["project", "show"])?;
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
        let _ = self.fwd(&["daemon", "stop"]);
    }
}

/// The principal as a build before the fixed roles (2026-09-29) stored it: its role one of the
/// words that build stored, `supervisor` among them, which this build's `AgentRole` does not read,
/// and of what a principal has gained since only the project it names. It is the same collection
/// as `fwd_core::model::Principal`, so what it writes is what a graph from then holds.
mod before {
    use ankurah::property::Ref;
    use ankurah::Component;
    use fwd_core::model::{PrincipalKind, Project};
    use serde::{Deserialize, Serialize};

    #[derive(Component, Debug, Clone, Serialize, Deserialize)]
    #[component(no_ffi)]
    pub struct Principal {
        pub project: Ref<Project>,
        #[active_type(LWW)]
        pub kind: PrincipalKind,
        #[active_type(LWW)]
        pub handle: String,
        #[active_type(LWW)]
        pub display_name: String,
        #[active_type(LWW)]
        pub auth_subject: Option<String>,
        #[active_type(LWW)]
        pub agent_role: Option<String>,
        pub active: bool,
    }
}

/// An agent that never selected a role holds none: it reads, and writes nothing until it selects
/// one ([`reads_but_writes_nothing_until_it_selects_a_role`]).
#[tokio::test(flavor = "multi_thread")]
async fn an_agent_that_never_selected_a_role_reads_but_writes_nothing_until_it_selects_one() -> Result<()> {
    let s = Scratch::new()?;
    let client = s.client().await?;
    client
        .while_writing(ops::ensure_principal(&client.graph, "impl-bare", "impl-bare", PrincipalKind::Agent, None))
        .await?;
    drop(client);
    reads_but_writes_nothing_until_it_selects_a_role(&s, "impl-bare")
}

/// An agent whose stored role is a word outside the set, as a build before the fixed roles stored
/// `supervisor`, holds none this build reads: it reads, and writes nothing until it selects one of
/// the set, as an agent that never selected one does
/// ([`reads_but_writes_nothing_until_it_selects_a_role`]).
#[tokio::test(flavor = "multi_thread")]
async fn an_agent_whose_stored_role_is_outside_the_set_reads_but_writes_nothing_until_it_selects_one() -> Result<()> {
    let s = Scratch::new()?;
    let client = s.client().await?;
    let agent = client
        .while_writing(async {
            let trx = client.node.context_async(DEFAULT_CONTEXT).await?.begin();
            let made = trx
                .create(&before::Principal {
                    project: client.graph.project(),
                    kind: PrincipalKind::Agent,
                    handle: "supervisor-old".into(),
                    display_name: "supervisor-old".into(),
                    auth_subject: None,
                    agent_role: Some("supervisor".into()),
                    active: true,
                })
                .await?
                .id();
            trx.commit().await?;
            Ok(made)
        })
        .await?;
    drop(client);
    // The daemon holds the word, as a client that did not write it reads it: an agent with no role
    // stored would be refused, and let in once it selects one, just as this one is.
    let client = s.client().await?;
    let stored: PrincipalView = client.graph.get(agent).await?;
    let unread = stored.agent_role().expect_err("this build reads the stored role").to_string();
    assert!(unread.contains("supervisor"), "the word it does not read: {unread}");
    drop(client);
    reads_but_writes_nothing_until_it_selects_a_role(&s, "supervisor-old")
}

/// What holds of `agent`, an agent of the scratch project that holds no role: its comment on a task
/// is refused with the command that selects a role, its own handle in it, and is not on the task;
/// its read of the task runs; and once it has selected a role, its comment is on the task, under
/// its handle.
fn reads_but_writes_nothing_until_it_selects_a_role(s: &Scratch, agent: &str) -> Result<()> {
    let task = s.json(&["task", "create", "Cut the release"])?["record"]["id"].as_str().expect("an id").to_string();
    let refused = s.refusal(&["--as", agent, "comment", &task, "still here"])?;
    let no_role = format!(
        "Error: `@{agent}` holds no role, and an agent selects one before it writes: `fwd principal role {agent} lead|triage|implementer|reviewer`"
    );
    assert!(refused.lines().any(|line| line == no_role), "{refused}");
    assert_eq!(written_on(s, &task)?, Vec::new(), "the comment that was refused is on the task");
    assert_eq!(s.json(&["--as", agent, "task", "show", &task])?["title"], "Cut the release");

    s.json(&["--as", agent, "principal", "role", agent, "implementer"])?;
    s.json(&["--as", agent, "comment", &task, "back at it"])?;
    assert_eq!(written_on(s, &task)?, [(agent.to_string(), "back at it".to_string())]);
    Ok(())
}

/// What is written on the task `task` (`fwd task show --include messages`), oldest first: each
/// message as its author's handle and its text.
fn written_on(s: &Scratch, task: &str) -> Result<Vec<(String, String)>> {
    let shown = s.json(&["task", "show", task, "--include", "messages"])?;
    let messages = shown["messages"].as_array().ok_or_else(|| anyhow!("no messages in {shown}"))?;
    let text = |value: &Value| value.as_str().map(str::to_string).ok_or_else(|| anyhow!("no text in {shown}"));
    messages.iter().map(|message| Ok((text(&message["author_handle"])?, text(&message["content"])?))).collect()
}
