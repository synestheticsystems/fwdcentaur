//! The reason a task is on hold for, as the CLI takes and prints it: the comment that keeps it, named
//! for people as a message's text is, what refuses a hold without one, and a comment of a hold that
//! does not read, which fails the command that would print the reason. And the comment a migration made
//! of such a reason, whose author may never have written it: every command that prints it with its
//! author says that it was carried over. Each test runs the CLI against a scratch daemon of its own.

use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::property::{Json, Ref};
use ankurah::EntityId;
use anyhow::{anyhow, Result};
use fwd_core::anchoring::git;
use fwd_core::daemon::{self, Autostart, Client};
use fwd_core::hold::HELD;
use fwd_core::model::{MessagePriority, MessageStatus, Migrated};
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

/// A message that leaves out when it was written: a component of the label of
/// `fwd_core::model::MessageRouting`, so that it is read as one, with fewer properties.
mod sparse {
    use ankurah::property::{Json, Ref};
    use ankurah::Component;
    use fwd_core::model::{MessagePriority, MessageStatus, Principal, Project, Task};
    use serde::{Deserialize, Serialize};

    #[derive(Component, Debug, Clone, Serialize, Deserialize)]
    #[component(label = "message", no_ffi)]
    pub struct MessageRouting {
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
    trx.create(&sparse::MessageRouting {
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

/// The reason a migration made a comment of is given as it was typed, a handle and a reference that
/// names nothing among it. Wherever the comment is printed with its author, it says that it was carried
/// over: as JSON under `migrated`, the migration's name, and for people after the author's name. A
/// comment someone wrote has no such key and no such words.
#[tokio::test]
async fn a_comment_a_migration_made_says_so_beside_its_author_and_no_other_does() -> Result<()> {
    const MIGRATION: &str = "ankurah-0.10/hold-reason";
    const TYPED: &str = "waits for @tester to rule, see [[the merge of 12]]";
    let s = Scratch::new()?;
    let task = s.made(&["task", "create", "Draw the panel"])?;
    let remark = s.made(&["comment", &task, "Draw it twice."])?;
    let client = s.client().await?;
    let graph = &client.graph;
    let trx = graph.begin();
    let carried = trx
        .create(&(
            fwd_core::model::MessageRouting {
                project: graph.project(),
                author: Ref::new(s.tester()?),
                created: i64::MAX,
                content: TYPED.into(),
                priority: MessagePriority::Next,
                status: MessageStatus::Active,
                task: Some(Ref::new(task.parse()?)),
                anchor: None,
                scope: None,
                decision: None,
                reply_to: None,
                thread: None,
                context: Json::new(json!({ MOVE_KEY: HELD })),
                resolved_by: None,
                resolved: None,
                edited: None,
                edited_by: None,
            },
            Migrated { migration: MIGRATION.into() },
        ))
        .await?
        .0
        .id()
        .to_base64();
    trx.commit().await?;

    // Each message as it is printed: its id and what it says of the migration, which is nothing where
    // there is no key.
    let marks = |messages: &Value| -> Vec<(String, Option<Value>)> {
        let messages = messages.as_array().into_iter().flatten();
        messages.map(|m| (m["id"].as_str().unwrap_or_default().to_string(), m.get("migrated").cloned())).collect()
    };
    let expected = vec![(remark.clone(), None), (carried.clone(), Some(json!(MIGRATION)))];
    // Ready, it is the next task.
    assert_eq!(marks(&s.json(&["task", "next"])?["messages"]), expected);
    assert_eq!(marks(&s.json(&["task", "explain", &task])?["messages"]), expected);

    s.json(&["task", "hold", &task, "--reason", "for a reason a later comment gives"])?;
    let shown = s.json(&["task", "show", &task, "--include", "messages"])?;
    assert_eq!(shown["hold_reason"], json!(TYPED));
    let of_the_hold = marks(&shown["messages"]).into_iter().filter(|(id, _)| expected.iter().any(|(e, _)| e == id));
    assert_eq!(of_the_hold.collect::<Vec<_>>(), expected);
    let text = s.text(&["task", "show", &task, "--include", "messages"])?;
    assert!(text.contains(&format!(" · hold: {TYPED}\n")), "the reason, with no author, says no more: {text}");
    assert!(text.contains(&format!("\n  @tester, carried over at the migration (id {}, ", short(&carried))), "{text}");
    assert!(text.contains(&format!("\n  @tester (id {}, ", short(&remark))), "{text}");

    assert_eq!(s.json(&["message", "show", &carried])?["migrated"], json!(MIGRATION));
    assert_eq!(s.json(&["message", "show", &remark])?.get("migrated"), None);
    let line = |id: &str| -> Result<String> {
        Ok(s.text(&["message", "show", id])?.lines().next().unwrap_or_default().to_string())
    };
    assert_eq!(line(&carried)?, format!("{carried} @tester, carried over at the migration [active]"));
    assert_eq!(line(&remark)?, format!("{remark} @tester [active]"));

    // A decision made in the comment, and one the comment cites, each name it by its author.
    s.json(&["decision", "create", "Draw it once", "--decision", "Once.", "--from", &carried])?;
    s.json(&["cite", &carried, "D1"])?;
    let shown = s.text(&["decision", "show", "D1"])?;
    assert_eq!(shown.matches("message tester, carried over at the migration: waits for").count(), 2, "{shown}");
    let log = s.text(&["decision", "export"])?;
    assert!(log.contains("” by tester, carried over at the migration"), "{log}");
    Ok(())
}
