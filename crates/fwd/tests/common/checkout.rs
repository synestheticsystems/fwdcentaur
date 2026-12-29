//! A checkout of a new project, with a daemon of its own, that a suite runs the command in as a person
//! does: what the suites on a task on hold, on its reason, on the exported log of decisions, on a
//! question's priority and on the relations a command prints share.

// Not every suite reads what the command prints for people, or what refuses it, or writes what no command
// makes.
#![allow(dead_code)]

use ankurah::EntityId;
use anyhow::{anyhow, Result};
use fwd_core::anchoring::git;
use fwd_core::daemon::{self, Autostart, Client};
use fwd_core::project::{NamedProject, Paths};
use serde_json::Value;
use std::path::PathBuf;
use std::process::{Command, Output};

/// A scratch directory holding a daemon's runtime and data directories and a checkout of a new
/// project, which the person `tester` joined. The daemon is stopped when the test ends.
pub struct Checkout {
    pub dir: tempfile::TempDir,
    root: PathBuf,
}

impl Checkout {
    /// The checkout, of a project named `name`.
    pub fn new(name: &str) -> Result<Checkout> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("app");
        std::fs::create_dir_all(&root)?;
        git(&root, &["init", "-q", "-b", "main"])?;
        git(&root, &["remote", "add", "origin", &format!("git@example.com:t/{name}.git")])?;
        let checkout = Checkout { dir, root };
        checkout.json(&["init", "--name", name, "--handle", "tester"])?;
        Ok(checkout)
    }

    /// `fwd --format <format> <args>` in the checkout, reaching this scratch daemon only, with none
    /// of the caller's settings that would choose another project, principal or scope.
    pub fn command(&self, format: &str, args: &[&str]) -> Command {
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
        command.args(["--format", format]).args(args);
        command
    }

    /// What `fwd --format <format> <args>` printed and said, and how it ended ([`Checkout::command`]).
    pub fn output(&self, format: &str, args: &[&str]) -> Result<Output> {
        Ok(self.command(format, args).output()?)
    }

    /// The standard output of `fwd --format <format> <args>`, which must succeed.
    pub fn printed(&self, format: &str, args: &[&str]) -> Result<String> {
        let out = self.output(format, args)?;
        if !out.status.success() {
            return Err(anyhow!("fwd {} failed: {}", args.join(" "), String::from_utf8_lossy(&out.stderr)));
        }
        Ok(String::from_utf8(out.stdout)?)
    }

    /// The JSON `fwd <args>` prints.
    pub fn json(&self, args: &[&str]) -> Result<Value> {
        Ok(serde_json::from_str(&self.printed("json", args)?)?)
    }

    /// What `fwd <args>` prints for people.
    pub fn text(&self, args: &[&str]) -> Result<String> {
        self.printed("text", args)
    }

    /// What refuses `fwd <args>`, which must fail.
    pub fn refusal(&self, args: &[&str]) -> Result<String> {
        let out = self.output("json", args)?;
        if out.status.success() {
            return Err(anyhow!("fwd {} was let through", args.join(" ")));
        }
        Ok(String::from_utf8(out.stderr)?)
    }

    /// The id of what `fwd <args>`, a command that makes something, made.
    pub fn made(&self, args: &[&str]) -> Result<String> {
        let made = self.json(args)?;
        Ok(made["record"]["id"].as_str().ok_or_else(|| anyhow!("no id under record in {made}"))?.to_string())
    }

    /// The folders of the checkout's daemon.
    pub fn paths(&self) -> Paths {
        Paths { runtime_dir: self.dir.path().join("run"), data_dir: self.dir.path().join("data") }
    }

    /// A client of the project, for what no command makes.
    pub async fn client(&self) -> Result<Client> {
        let shown = self.json(&["project", "show"])?;
        let project = NamedProject {
            id: shown["id"].as_str().ok_or_else(|| anyhow!("no id in {shown}"))?.parse()?,
            name: shown["name"].as_str().unwrap_or_default().to_string(),
        };
        daemon::ensure_daemon(&self.paths(), &project, Autostart::Never).await
    }

    /// The id of the person `tester`'s principal.
    pub fn tester(&self) -> Result<EntityId> {
        let me = self.json(&["whoami"])?;
        Ok(me["principal"]["id"].as_str().ok_or_else(|| anyhow!("no principal in {me}"))?.parse()?)
    }
}

impl Drop for Checkout {
    fn drop(&mut self) {
        let _ = self.output("json", &["daemon", "stop"]);
    }
}
