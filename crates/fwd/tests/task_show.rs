//! What `fwd task show` prints of a task: the keys of its JSON, whatever the task leaves out; and what
//! `--include` adds after the checklist, so that a task's thread and its links can be read from the
//! command line (task 4ujMsNeQ, "Let fwd task show print the task's comments and replies"):
//! `messages`, each thread under its first message, and `relations`, what the task points at and what
//! points at it, each as JSON and as text. Each test runs the CLI against a scratch daemon of its own.

use ankurah::EntityId;
use anyhow::{anyhow, Result};
use fwd_core::anchoring::git;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::Command;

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
        git(&root, &["remote", "add", "origin", "git@example.com:t/show.git"])?;
        let scratch = Scratch { dir, root };
        scratch.run(&["init", "--name", "show", "--handle", "tester"])?;
        Ok(scratch)
    }

    /// What `fwd <args>` prints in the checkout, reaching this scratch daemon only, with none of
    /// the caller's settings that would choose another project, principal or scope.
    fn run(&self, args: &[&str]) -> Result<String> {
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
        let out = command.args(args).output()?;
        if !out.status.success() {
            return Err(anyhow!("fwd {} failed: {}", args.join(" "), String::from_utf8_lossy(&out.stderr)));
        }
        Ok(String::from_utf8(out.stdout)?)
    }

    /// The JSON `fwd --format json <args>` prints.
    fn json(&self, args: &[&str]) -> Result<Value> {
        Ok(serde_json::from_str(&self.run(&[&["--format", "json"][..], args].concat())?)?)
    }

    /// The id of what `fwd <args>`, a command that makes something, made.
    fn made(&self, args: &[&str]) -> Result<String> {
        let printed = self.json(args)?;
        Ok(printed["record"]["id"].as_str().ok_or_else(|| anyhow!("no id under record in {printed}"))?.to_string())
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = self.run(&["daemon", "stop"]);
    }
}

/// The first eight characters of an id, as the text gives them.
fn short(id: &str) -> &str {
    &id[..8]
}

/// `text` with one word for how long ago each message was written, `just now` or `<n>m ago`, which goes by
/// how long the test takes.
fn ages_put_out(text: &str) -> String {
    let aged = |line: &str| {
        let (head, age) = line.rsplit_once(", ")?;
        (age == "just now)" || age.ends_with(" ago)")).then(|| format!("{head}, AGE)"))
    };
    text.split('\n').map(|line| aged(line).unwrap_or_else(|| line.to_string())).collect::<Vec<_>>().join("\n")
}

/// The keys of a task as every command prints one, in their alphabetical order.
const KEYS: [&str; 19] = [
    "assignee",
    "closed",
    "closed_reason",
    "context",
    "created",
    "created_by",
    "done_when",
    "hold_reason",
    "id",
    "labels",
    "needs_review",
    "not_before",
    "priority",
    "readiness",
    "status",
    "title",
    "updated",
    "what",
    "why",
];

/// The keys of `printed`, an object, in their alphabetical order.
fn keys(printed: &Value) -> Vec<&str> {
    let mut keys: Vec<&str> = printed.as_object().into_iter().flatten().map(|(key, _)| key.as_str()).collect();
    keys.sort();
    keys
}

/// A task filed with nothing but its title is listed and shown with every key a task has, its texts
/// empty, its priority none and its labels an empty list; `fwd task show` adds its scopes and its
/// checklist to those keys, and, for one that is assigned and worked in a scope, its assignee's handle
/// and that scope's title.
#[test]
fn a_task_is_printed_with_the_same_keys_whatever_it_leaves_out() -> Result<()> {
    let s = Scratch::new()?;
    let bare = s.made(&["task", "create", "Retry on disconnect"])?;
    let listed = s.json(&["task", "list"])?;
    assert_eq!(listed.as_array().map(Vec::len), Some(1), "{listed}");
    let shown = s.json(&["task", "show", &bare])?;
    let mut expected = [&KEYS[..], &["progress", "scopes", "steps", "worked_in"]].concat();
    expected.sort();
    assert_eq!((keys(&listed[0]), keys(&shown)), (KEYS.to_vec(), expected.clone()));
    for printed in [&listed[0], &shown] {
        let said = json!([printed["title"], printed["what"], printed["why"], printed["done_when"]]);
        assert_eq!(said, json!(["Retry on disconnect", "", "", ""]));
        assert_eq!((&printed["priority"], &printed["labels"]), (&Value::Null, &json!([])));
    }

    let scope = s.made(&["scope", "create", "Replication", "--intention", "Rejoin fast"])?;
    let given = ["--what", "Double the delay.", "--why", "Laptops drop.", "--done-when", "One rejoins."];
    let ranked = ["--priority", "now", "--label", "bug,cli", "--scope", &scope];
    let full = s.made(&[&["task", "create", "Cap the backoff"][..], &given, &ranked].concat())?;
    s.run(&["task", "assign", &full, "@tester"])?;
    let shown = s.json(&["task", "show", &full])?;
    expected.extend(["assignee_handle", "worked_in_title"]);
    expected.sort();
    assert_eq!(keys(&shown), expected);
    let said = json!([shown["what"], shown["why"], shown["done_when"], shown["priority"], shown["labels"]]);
    assert_eq!(said, json!(["Double the delay.", "Laptops drop.", "One rejoins.", 1, ["bug", "cli"]]));
    Ok(())
}

/// `--include messages` gives the task's comments and questions and their replies, oldest first:
/// in the JSON as `messages`, each with its author's handle, its status and, for a question asked
/// of one principal, that principal's handle; in the text after the checklist, each thread under
/// its first message, with who wrote it, whom it asks, the start of its id, whether it is active or
/// resolved and how long ago it was written, and its text beneath. Without it, neither.
#[test]
fn include_messages_gives_each_thread_under_its_first_message() -> Result<()> {
    let s = Scratch::new()?;
    let task = s.made(&["task", "create", "Retry on disconnect"])?;
    let comment = s.made(&["comment", &task, "what if we retried?"])?;
    let reply = s.made(&["reply", &comment, "- with a backoff\n- capped"])?;
    s.run(&["--as", "impl-a", "principal", "add", "impl-a", "--role", "implementer"])?;
    let question = s.made(&["--as", "impl-a", "ask", "--to", "@tester", "--about", &task, "is 30s the cap?"])?;
    s.run(&["message", "resolve", &question])?;

    let shown = s.json(&["task", "show", &task, "--include", "messages"])?;
    let messages = shown["messages"].as_array().ok_or_else(|| anyhow!("no messages in {shown}"))?;
    let got: Vec<Value> = messages
        .iter()
        .map(|m| json!([m["id"], m["author_handle"], m["status"], m["thread"], m["to_handle"]]))
        .collect();
    assert_eq!(
        got,
        [
            json!([comment, "tester", "active", null, null]),
            json!([reply, "tester", "active", comment, null]),
            json!([question, "impl-a", "resolved", null, "tester"]),
        ],
        "{shown}"
    );
    assert_eq!(s.json(&["task", "show", &task])?.get("messages"), None, "only when asked for");

    let text = ages_put_out(&s.run(&["task", "show", &task, "--include", "messages", "--format", "text"])?);
    let expected = format!(
        "messages:
  @tester (id {}, active, AGE)
    what if we retried?
    @tester (id {}, active, AGE)
      - with a backoff
      - capped
  @impl-a asks @tester (id {}, resolved, AGE)
    is 30s the cap?
",
        short(&comment),
        short(&reply),
        short(&question)
    );
    assert!(text.ends_with(&expected), "{text}");
    Ok(())
}

/// `--include relations` gives what the task points at and what points at it: in the JSON as
/// `relations`, `out` and `in`, each relation as `fwd relations` prints it with the thing at its
/// other end named; in the text after the checklist, each as a line saying which way it goes, with
/// the relation's status when it is not accepted.
#[test]
fn include_relations_gives_what_the_task_points_at_and_what_points_at_it() -> Result<()> {
    let s = Scratch::new()?;
    let task = s.made(&["task", "create", "Retry on disconnect"])?;
    let connector = s.made(&["task", "create", "Connector"])?;
    let jitter = s.made(&["task", "create", "Add jitter", "--under", &task])?;
    s.run(&["link", &task, "depends_on", &connector])?;
    s.run(&["link", &task, "relates_to", &jitter, "--propose"])?;

    let shown = s.json(&["task", "show", &task, "--include", "relations"])?;
    let ends = |side: &str| -> Vec<Value> {
        shown["relations"][side]
            .as_array()
            .into_iter()
            .flatten()
            .map(|r| json!([r["kind"], r["status"], r["other"]["id"], r["other"]["kind"], r["other"]["name"]]))
            .collect()
    };
    assert_eq!(
        ends("out"),
        [
            json!(["depends_on", "accepted", connector, "task", "Connector"]),
            json!(["relates_to", "proposed", jitter, "task", "Add jitter"]),
        ],
        "{shown}"
    );
    assert_eq!(ends("in"), [json!(["subtask_of", "accepted", jitter, "task", "Add jitter"])], "{shown}");
    assert_eq!(s.json(&["task", "show", &task])?.get("relations"), None, "only when asked for");

    let text = s.run(&["task", "show", &task, "--include", "relations", "--format", "text"])?;
    let expected = format!(
        "relations:
  this depends_on Connector (task, {})
  this relates_to Add jitter (task, {}) [proposed]
  Add jitter (task, {}) subtask_of this
",
        short(&connector),
        short(&jitter),
        short(&jitter)
    );
    assert!(text.ends_with(&expected), "{text}");

    // Both at once, in either order: the relations first, then the thread.
    let both = s.run(&["task", "show", &task, "--include", "messages,relations", "--format", "text"])?;
    assert!(both.ends_with(&format!("{expected}messages: none\n")), "{both}");
    Ok(())
}

/// The relations a task is filed with are made at one moment, so they are listed by their ids, in one
/// order each time.
#[test]
fn relations_made_at_one_moment_are_listed_by_their_ids() -> Result<()> {
    let s = Scratch::new()?;
    let mut create = vec!["task".to_string(), "create".into(), "Retry on disconnect".into()];
    for title in ["Bill", "Cap", "Double", "Jitter", "Log", "Name"] {
        create.extend(["--after".to_string(), s.made(&["task", "create", title])?]);
    }
    let create: Vec<&str> = create.iter().map(String::as_str).collect();
    // Filed again until the relations' ids come in another order than the ids' texts, by which the
    // daemon's store happens to hand records out: a list that left the tie to the store would show it.
    loop {
        let task = s.made(&create)?;
        let shown = s.json(&["task", "show", &task, "--include", "relations"])?;
        let out = shown["relations"]["out"].as_array().ok_or_else(|| anyhow!("no relations in {shown}"))?;
        let listed: Vec<EntityId> =
            out.iter().map(|r| Ok(r["id"].as_str().unwrap_or_default().parse()?)).collect::<Result<_>>()?;
        let mut by_id = listed.clone();
        by_id.sort();
        assert_eq!((listed.len(), &listed), (6, &by_id));
        if !by_id.is_sorted_by_key(|id| id.to_base64()) {
            return Ok(());
        }
    }
}
