//! A task on hold through the CLI (D281, "A task on hold has the status on hold: it is in progress
//! nowhere"): which tasks `fwd task hold` takes, and what ends a hold. Each test runs the CLI
//! against a scratch daemon of its own.

use anyhow::{anyhow, Result};
use fwd_core::anchoring::git;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::{Command, Output};

/// Why the tasks here are put on hold.
const REASON: &str = "waits for the merge of pull request 12";

/// A scratch directory holding the daemon's runtime and data directories and a checkout of a new
/// project, which the person `tester` joined. The daemon is stopped when the test ends.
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
        git(&root, &["remote", "add", "origin", "git@example.com:t/hold.git"])?;
        let scratch = Scratch { dir, root };
        scratch.run(&["init", "--name", "hold", "--handle", "tester"])?;
        Ok(scratch)
    }

    /// `fwd --format <format> <args>` in the checkout, reaching this scratch daemon only, with none
    /// of the caller's settings that would choose another project, principal or scope.
    fn output(&self, format: &str, args: &[&str]) -> Result<Output> {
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
        Ok(command.args(["--format", format]).args(args).output()?)
    }

    /// The standard output of `fwd --format <format> <args>`, which must succeed.
    fn printed(&self, format: &str, args: &[&str]) -> Result<String> {
        let out = self.output(format, args)?;
        if !out.status.success() {
            return Err(anyhow!("fwd {} failed: {}", args.join(" "), String::from_utf8_lossy(&out.stderr)));
        }
        Ok(String::from_utf8(out.stdout)?)
    }

    /// The JSON `fwd <args>` prints.
    fn run(&self, args: &[&str]) -> Result<Value> {
        Ok(serde_json::from_str(&self.printed("json", args)?)?)
    }

    /// What refuses `fwd <args>`, which must fail.
    fn refusal(&self, args: &[&str]) -> Result<String> {
        let out = self.output("json", args)?;
        if out.status.success() {
            return Err(anyhow!("fwd {} was let through", args.join(" ")));
        }
        Ok(String::from_utf8(out.stderr)?)
    }

    /// Files a task titled `title`, with `args` after it: its id.
    fn file(&self, title: &str, args: &[&str]) -> Result<String> {
        let made = self.run(&[&["task", "create", title][..], args].concat())?;
        Ok(made["record"]["id"].as_str().ok_or_else(|| anyhow!("no id under record in {made}"))?.to_string())
    }

    /// Puts the task `id` on hold for [`REASON`]: what the command prints of it.
    fn hold(&self, id: &str) -> Result<Value> {
        self.run(&["task", "hold", id, "--reason", REASON])
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = self.run(&["daemon", "stop"]);
    }
}

/// `fwd task hold` parks work someone could otherwise start or go on with: it takes an open task
/// and one in progress, and refuses a task of any other status, saying what its status is and
/// writing nothing.
#[test]
fn hold_takes_an_open_task_or_one_in_progress_and_refuses_any_other_saying_its_status() -> Result<()> {
    let s = Scratch::new()?;
    let open = s.file("Cap the backoff", &[])?;
    assert_eq!(s.hold(&open)?["hold"], json!(REASON));
    let started = s.file("Retry on disconnect", &[])?;
    s.run(&["task", "start", &started])?;
    assert_eq!(s.hold(&started)?["hold"], json!(REASON));

    let proposed = s.file("Log each retry", &["--propose"])?;
    let done = s.file("Name the page", &[])?;
    s.run(&["task", "done", &done])?;
    for (task, status) in [(&proposed, "proposed"), (&done, "done")] {
        let refusal = s.refusal(&["task", "hold", task, "--reason", REASON])?;
        let says = format!("task is {status}; only an open task or one in progress is put on hold");
        assert!(refusal.contains(&says), "{refusal}");
        assert_eq!(s.run(&["task", "show", task])?["hold"], Value::Null, "nothing was written");
    }
    Ok(())
}

/// A hold lasts until the task is released or moved. `fwd task start` starts a task on hold that
/// is open underneath, and that ends its hold; of one in progress underneath it is refused, saying
/// that a release resumes it; `fwd task release` returns the task to what it was, in progress; and
/// a move of a task on hold, here `fwd task done`, ends the hold with the move.
#[test]
fn a_hold_ends_with_a_release_or_the_tasks_next_move_and_a_start_resumes_nothing() -> Result<()> {
    let s = Scratch::new()?;
    let task = s.file("Retry on disconnect", &[])?;
    let stands = |status: &str, hold: Value| -> Result<()> {
        let shown = s.run(&["task", "show", &task])?;
        assert_eq!((&shown["status"], &shown["hold"]), (&json!(status), &hold), "{shown}");
        Ok(())
    };
    s.hold(&task)?;
    s.run(&["task", "start", &task])?;
    stands("in_progress", Value::Null)?;

    s.hold(&task)?;
    let refusal = s.refusal(&["task", "start", &task])?;
    let says = "task is on hold, and in progress underneath; release it to resume it (`fwd task release <task>`)";
    assert!(refusal.contains(says), "{refusal}");
    assert_eq!(s.run(&["task", "show", &task])?["hold"], json!(REASON), "it stays on hold");
    s.run(&["task", "release", &task])?;
    stands("in_progress", Value::Null)?;

    s.hold(&task)?;
    assert_eq!(s.run(&["task", "done", &task])?["status"], json!("done"));
    stands("done", Value::Null)?;
    Ok(())
}
