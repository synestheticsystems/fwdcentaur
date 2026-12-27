//! The reason a task is on hold for, as the CLI takes and prints it: the comment that keeps it, named
//! for people as a message's text is, what refuses a hold without one, and a comment of a hold that
//! does not read, which fails the command that would print the reason. Each test runs the CLI against
//! a scratch daemon of its own.

use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::property::{Json, Ref};
use ankurah::EntityId;
use anyhow::{anyhow, Result};
use fwd_core::anchoring::git;
use fwd_core::daemon::{self, Autostart, Client};
use fwd_core::hold::HELD;
use fwd_core::model::{MessagePriority, MessageStatus};
use fwd_core::ops::MOVE_KEY;
use fwd_core::project::{NamedProject, Paths};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::{Command, Output};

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
        git(&root, &["remote", "add", "origin", "git@example.com:t/reason.git"])?;
        let scratch = Scratch { dir, root };
        scratch.json(&["init", "--name", "reason", "--handle", "tester"])?;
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
    fn json(&self, args: &[&str]) -> Result<Value> {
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

    /// The id of what `fwd <args>`, a command that makes something, made.
    fn made(&self, args: &[&str]) -> Result<String> {
        let made = self.json(args)?;
        Ok(made["record"]["id"].as_str().ok_or_else(|| anyhow!("no id under record in {made}"))?.to_string())
    }

    /// A client of the project, for what no command makes.
    async fn client(&self) -> Result<Client> {
        let shown = self.json(&["project", "show"])?;
        let project = NamedProject {
            id: shown["id"].as_str().ok_or_else(|| anyhow!("no id in {shown}"))?.parse()?,
            name: shown["name"].as_str().unwrap_or_default().to_string(),
        };
        let paths = Paths { runtime_dir: self.dir.path().join("run"), data_dir: self.dir.path().join("data") };
        daemon::ensure_daemon(&paths, &project, Autostart::Never).await
    }

    /// The id of the person `tester`'s principal.
    fn tester(&self) -> Result<EntityId> {
        let me = self.json(&["whoami"])?;
        Ok(me["principal"]["id"].as_str().ok_or_else(|| anyhow!("no principal in {me}"))?.parse()?)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = self.output("json", &["daemon", "stop"]);
    }
}

/// The first eight characters of an id, as the text gives them.
fn short(id: &str) -> &str {
    &id[..8]
}

/// `fwd task hold` keeps its reason as one comment on the task by whoever ran it, whose text is the
/// reason alone. The JSON gives the text as it is stored, by each command that prints the task; for
/// people `fwd task show` names what the reason names, a person by handle and a task by title. A hold
/// given no reason is refused and leaves the task and its comments as they were.
#[test]
fn a_holds_reason_is_kept_as_a_comment_and_named_for_people() -> Result<()> {
    let s = Scratch::new()?;
    let (task, other) = (s.made(&["task", "create", "Draw the panel"])?, s.made(&["task", "create", "Name the page"])?);
    s.refusal(&["task", "hold", &task])?;
    let shown = s.json(&["task", "show", &task, "--include", "messages"])?;
    assert_eq!(json!([shown["status"], shown["messages"]]), json!(["open", []]));

    let typed = format!("waits for @tester to rule on [[{}]]", short(&other));
    let stored = format!("waits for [[{}]] to rule on [[{other}]]", s.tester()?.to_base64());
    assert_eq!(s.json(&["task", "hold", &task, "--reason", &typed])?["hold_reason"], json!(stored));
    let shown = s.json(&["task", "show", &task, "--include", "messages"])?;
    assert_eq!(shown["hold_reason"], json!(stored));
    let messages = shown["messages"].as_array().ok_or_else(|| anyhow!("no messages in {shown}"))?;
    let [comment] = &messages[..] else { panic!("one comment: {shown}") };
    let said = json!([comment["author_handle"], comment["content"], comment["context"]]);
    assert_eq!(said, json!(["tester", stored, {"move": "held"}]));
    let text = s.text(&["task", "show", &task])?;
    assert!(text.contains(" · hold: waits for @tester to rule on [Name the page]\n"), "{text}");
    Ok(())
}

/// A message that leaves out when it was written: a component of the name of
/// `fwd_core::model::Message`, so that it is read as one, with fewer properties.
mod sparse {
    use ankurah::property::{Json, Ref};
    use ankurah::Component;
    use fwd_core::model::{MessagePriority, MessageStatus, Principal, Project, Task};
    use serde::{Deserialize, Serialize};

    #[derive(Component, Debug, Clone, Serialize, Deserialize)]
    #[component(no_ffi)]
    pub struct Message {
        pub project: Ref<Project>,
        pub author: Ref<Principal>,
        #[active_type(YrsString)]
        pub content: String,
        #[active_type(LWW)]
        pub priority: MessagePriority,
        #[active_type(LWW)]
        pub status: MessageStatus,
        pub task: Option<Ref<Task>>,
        pub context: Json,
    }
}

/// A comment of a hold that does not read fails each command that would print its reason, and none of
/// them prints the task as on hold for no reason; `fwd context`, which counts the tasks on hold and
/// gives no reason, still answers.
#[tokio::test]
async fn a_comment_of_a_hold_that_does_not_read_fails_the_command_that_would_give_the_reason() -> Result<()> {
    let s = Scratch::new()?;
    let task = s.made(&["task", "create", "Draw the panel"])?;
    s.json(&["task", "assign", &task, "tester"])?;
    s.json(&["task", "hold", &task, "--reason", "waits for the review"])?;
    let client = s.client().await?;
    let trx = client.node.context_async(DEFAULT_CONTEXT).await?.begin();
    trx.create(&sparse::Message {
        project: client.graph.project(),
        author: Ref::new(s.tester()?),
        content: "waits for a name".into(),
        priority: MessagePriority::Next,
        status: MessageStatus::Active,
        task: Some(Ref::new(task.parse()?)),
        context: Json::new(json!({ MOVE_KEY: HELD })),
    })
    .await?;
    trx.commit().await?;
    for args in [&["task", "show", &task][..], &["task", "explain", &task], &["task", "list"], &["graph"]] {
        let refusal = s.refusal(args)?;
        let says = format!("why the task {task} is on hold could not be read");
        assert!(refusal.contains(&says), "{args:?}: {refusal}");
    }
    let held = s.text(&["context", "--include", "assigned"])?;
    assert!(held.contains("On hold: 1"), "{held}");
    Ok(())
}
