//! A task on hold through the CLI (D281, "A task on hold has the status on hold: it is in progress
//! nowhere"): which tasks `fwd task hold` takes and that it takes each for a reason, what ends a
//! hold, how each command that prints or lists a task gives one on hold, and what `fwd task list
//! --status` lists. Each test runs the CLI against a scratch daemon of its own.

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

    /// What `fwd <args>` prints for people.
    fn text(&self, args: &[&str]) -> Result<String> {
        self.printed("text", args)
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

    /// The ids of the tasks `fwd task list <args>` lists, in one order whatever order it lists
    /// them in.
    fn listed(&self, args: &[&str]) -> Result<Vec<String>> {
        let listed = self.run(&[&["task", "list"][..], args].concat())?;
        let mut ids: Vec<String> =
            listed.as_array().into_iter().flatten().filter_map(|t| t["id"].as_str().map(str::to_string)).collect();
        ids.sort();
        Ok(ids)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = self.run(&["daemon", "stop"]);
    }
}

/// `ids` in the order [`Scratch::listed`] gives them.
fn sorted<const N: usize>(ids: [&str; N]) -> Vec<String> {
    let mut ids: Vec<String> = ids.iter().map(|id| id.to_string()).collect();
    ids.sort();
    ids
}

/// `fwd task hold` parks work someone could otherwise start or go on with: it takes an open task and
/// one in progress, and one on hold already, which it gives another reason, and refuses a task of any
/// other status, saying what its status is and writing nothing.
#[test]
fn hold_takes_a_task_open_in_progress_or_on_hold_and_refuses_any_other_saying_its_status() -> Result<()> {
    let s = Scratch::new()?;
    let open = s.file("Cap the backoff", &[])?;
    assert_eq!(s.hold(&open)?["hold_reason"], json!(REASON));
    let started = s.file("Retry on disconnect", &[])?;
    s.run(&["task", "start", &started])?;
    assert_eq!(s.hold(&started)?["hold_reason"], json!(REASON));
    let again = s.run(&["task", "hold", &started, "--reason", "waits for the review"])?;
    assert_eq!((&again["status"], &again["hold_reason"]), (&json!("on_hold"), &json!("waits for the review")));

    let proposed = s.file("Log each retry", &["--propose"])?;
    let done = s.file("Name the page", &[])?;
    s.run(&["task", "done", &done])?;
    for (task, status) in [(&proposed, "proposed"), (&done, "done")] {
        let refusal = s.refusal(&["task", "hold", task, "--reason", REASON])?;
        let says = format!("task is {status}; only a task that is open, in progress or on hold already is put on hold");
        assert!(refusal.contains(&says), "{refusal}");
        assert_eq!(s.run(&["task", "show", task])?["hold_reason"], Value::Null, "nothing was written");
    }
    Ok(())
}

/// `fwd task hold` takes a reason, which is what a person reads where the tasks on hold are listed:
/// a blank one is refused in the words a move that wants a note is refused in, and nothing is
/// written.
#[test]
fn hold_refuses_a_blank_reason_and_writes_nothing() -> Result<()> {
    let s = Scratch::new()?;
    let task = s.file("Cap the backoff", &[])?;
    for blank in ["", "  "] {
        let refusal = s.refusal(&["task", "hold", &task, "--reason", blank])?;
        assert!(refusal.contains("hold needs a note saying why"), "{refusal}");
        let shown = s.run(&["task", "show", &task])?;
        assert_eq!((&shown["status"], &shown["hold_reason"]), (&json!("open"), &Value::Null), "{shown}");
    }
    Ok(())
}

/// A task is on hold until it is released or moved. `fwd task release` returns it to open, though it was
/// in progress before the hold, and on a task that is not on hold succeeds and changes nothing; `fwd task
/// start` takes a task on hold up again; and `fwd task submit` and `fwd task done` finish one from on hold.
#[test]
fn a_task_on_hold_is_released_to_open_started_again_or_finished_by_its_next_move() -> Result<()> {
    let s = Scratch::new()?;
    let task = s.file("Retry on disconnect", &[])?;
    let stands = |status: &str, hold: Value| -> Result<Value> {
        let shown = s.run(&["task", "show", &task])?;
        assert_eq!((&shown["status"], &shown["hold_reason"]), (&json!(status), &hold), "{shown}");
        Ok(shown)
    };
    s.run(&["task", "start", &task])?;
    s.hold(&task)?;
    stands("on_hold", json!(REASON))?;
    let released = s.run(&["task", "release", &task])?;
    assert_eq!((&released["status"], &released["hold_reason"]), (&json!("open"), &Value::Null), "{released}");
    let before = stands("open", Value::Null)?;
    s.run(&["task", "release", &task])?;
    assert_eq!(stands("open", Value::Null)?, before, "a release of a task that is not on hold writes nothing");

    s.hold(&task)?;
    assert_eq!(s.run(&["task", "start", &task])?["status"], json!("in_progress"));
    stands("in_progress", Value::Null)?;

    s.hold(&task)?;
    s.run(&["task", "done", &task])?;
    stands("done", Value::Null)?;
    let submitted = s.file("Cap the backoff", &["--needs-review"])?;
    s.hold(&submitted)?;
    let review = s.run(&["task", "submit", &submitted, "--evidence", "commit 61d5e13"])?;
    assert_eq!(review["status"], json!("in_review"));
    Ok(())
}

/// A task on hold reads `on_hold`, and `in_progress` nowhere, in every command that prints a
/// task's status: the answer of `fwd task hold` itself, `task show`, `task explain`, `task list`,
/// `graph` and `scope show`, as JSON and in the line for people; where another record's lines name the
/// task, a checklist it is a step of and a decision it cites; and `fwd capabilities` lists the word.
/// Each that prints the task gives the reason of its hold as `hold_reason`, which `task show` prints for
/// people as `hold: <reason>`.
#[test]
fn a_task_on_hold_reads_on_hold_wherever_a_command_prints_its_status() -> Result<()> {
    let s = Scratch::new()?;
    let scope = s.run(&["scope", "create", "Replication", "--intention", "Rejoin fast"])?["record"]["id"].clone();
    let scope = scope.as_str().unwrap_or_default();
    let task = s.file("Retry on disconnect", &["--scope", scope])?;
    s.run(&["--scope", scope, "task", "start", &task])?;
    let held = s.hold(&task)?;
    assert_eq!((&held["status"], &held["hold_reason"]), (&json!("on_hold"), &json!(REASON)), "{held}");

    for printed in [
        &s.run(&["task", "show", &task])?,
        &s.run(&["task", "explain", &task])?,
        &s.run(&["task", "list"])?[0],
        &s.run(&["graph"])?["tasks"][0],
        &s.run(&["scope", "show", scope])?["tasks"][0],
    ] {
        assert_eq!((&printed["status"], &printed["hold_reason"]), (&json!("on_hold"), &json!(REASON)), "{printed}");
    }
    let line = format!("{task} Retry on disconnect [on_hold] (not_ready)\n");
    assert_eq!(s.text(&["task", "list"])?, line);
    let shown = s.text(&["task", "show", &task])?;
    assert!(shown.starts_with(&line) && shown.contains(&format!(" · hold: {REASON}\n")), "{shown}");

    let review = s.file("Review the retry", &[])?;
    s.run(&["step", "add", &review, &task])?;
    assert_eq!(s.run(&["step", "list", &review])?[0]["status"], "on_hold");
    assert!(s.text(&["step", "list", &review])?.contains("Retry on disconnect (task, on_hold)"));
    s.run(&["decision", "create", "Retry three times", "--decision", "Three times, then give up."])?;
    s.run(&["cite", &task, "D1"])?;
    assert_eq!(s.run(&["decision", "show", "D1"])?["cited_by"][0]["status"], "on_hold");

    let statuses = s.run(&["capabilities"])?["task_statuses"].clone();
    assert_eq!(
        statuses,
        json!(["proposed", "open", "in_progress", "on_hold", "in_review", "done", "cancelled", "rejected"])
    );
    Ok(())
}

/// `fwd task list --status on_hold` lists the tasks on hold, and `--status open` and `--status
/// in_progress` leave them out, so that each task stands in one of the lists; released, a task is among
/// the open ones.
#[test]
fn the_status_filter_lists_a_task_on_hold_as_on_hold_alone() -> Result<()> {
    let s = Scratch::new()?;
    let open = s.file("Cap the backoff", &[])?;
    let started = s.file("Retry on disconnect", &[])?;
    let held = s.file("Name the page", &[])?;
    for task in [&started, &held] {
        s.run(&["task", "start", task])?;
    }
    s.hold(&held)?;
    assert_eq!(s.listed(&["--status", "on_hold"])?, [held.as_str()]);
    assert_eq!(s.listed(&["--status", "open"])?, [open.as_str()]);
    assert_eq!(s.listed(&["--status", "in_progress"])?, [started.as_str()]);
    assert_eq!(s.listed(&[])?.len(), 3, "the list of the tasks not finished holds them all");
    assert_eq!(s.listed(&["--ready"])?, [open.as_str()], "a task on hold is not ready");

    s.run(&["task", "release", &held])?;
    assert_eq!(s.listed(&["--status", "on_hold"])?, [""; 0]);
    assert_eq!(s.listed(&["--status", "open"])?, sorted([&open, &held]));
    Ok(())
}
