//! An agent that holds no role, through the CLI against a scratch daemon of the test's own
//! (docs/design/cli.md, "Global flags"): it reads as any principal does, a command that writes
//! work into the project is refused with the command that selects a role, and once it has
//! selected one it writes. An agent names itself with a role, so no command makes one without:
//! a graph holds one from before the fixed roles, and the test writes one through a client.

use anyhow::{anyhow, Result};
use fwd_core::anchoring::git;
use fwd_core::daemon::{self, Autostart, Client};
use fwd_core::model::PrincipalKind;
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

/// An agent with no role is refused a command that writes work into the project, with the command
/// that selects a role, and its reads run as before; once it has selected a role, it writes.
#[tokio::test(flavor = "multi_thread")]
async fn an_agent_with_no_role_reads_and_writes_nothing_until_it_selects_one() -> Result<()> {
    let s = Scratch::new()?;
    let task = s.json(&["task", "create", "Cut the release"])?["record"]["id"].as_str().expect("an id").to_string();
    let client = s.client().await?;
    client
        .while_writing(ops::ensure_principal(&client.graph, "impl-bare", "impl-bare", PrincipalKind::Agent, None))
        .await?;
    drop(client);

    let refused = s.refusal(&["--as", "impl-bare", "comment", &task, "still here"])?;
    assert!(
        refused.lines().any(|line| line
            == "Error: `@impl-bare` holds no role, and an agent selects one before it writes: `fwd principal role impl-bare lead|triage|implementer|reviewer`"),
        "{refused}"
    );
    assert_eq!(s.json(&["--as", "impl-bare", "task", "show", &task])?["title"], "Cut the release");

    s.json(&["--as", "impl-bare", "principal", "role", "impl-bare", "implementer"])?;
    s.json(&["--as", "impl-bare", "comment", &task, "back at it"])?;
    Ok(())
}
