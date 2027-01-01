//! What the commands print of a message: the keys of its JSON and their values, whatever the message
//! says or leaves out, a comment on each kind of record, a question of each form, a reply, one edited
//! and one resolved; which of them `--open` lists, and how soon a forward wants a look; and the order
//! in which `fwd message list` lists them, by when each was written and then by its id, since a store
//! hands them out in no order. What a client that holds a message hears of an edit of it. And of
//! a message that names a record by an id the record had before it was renumbered, how it prints and when
//! an edit of it writes.

#[path = "../../fwd-core/tests/common/highlight.rs"]
mod highlight;
#[path = "../../fwd-core/tests/common/message.rs"]
mod message;

mod common;
#[path = "common/environment.rs"]
mod environment;

use ankurah::error::RetrievalError;
use ankurah::property::{Json, Ref};
use ankurah::signals::{Peek, Subscribe};
use ankurah::EntityId;
use ankurah_commons::records::EditedView;
use anyhow::{anyhow, Result};
use common::Scratch;
use fwd_core::daemon::{self, Autostart, Client};
use fwd_core::messages::{self, MessageParts};
use fwd_core::model::{AgentRole, FormerId, MessageRouting, PlacementView, PrincipalKind};
use fwd_core::ops::{self, CreateDecision, CreateScope};
use fwd_core::project::{self, Paths};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// The project `simulator` in a scratch daemon of its own, which the person Ines acts in, its checkout,
/// and a client of that daemon.
struct Simulator {
    client: Client,
    ines: EntityId,
    checkout: PathBuf,
    paths: Paths,
    _root: Scratch,
}

impl Simulator {
    async fn new() -> Result<Simulator> {
        let root = Scratch::new()?;
        let paths = root.paths("run", "data");
        let checkout = root.path().join("simulator");
        std::fs::create_dir(&checkout)?;
        let options = project::InitOptions { name: Some("simulator"), ..Default::default() };
        let project = project::init(&paths, &checkout, options)?.0.project;
        let spawn = Autostart::Spawn { daemon_bin: PathBuf::from(env!("CARGO_BIN_EXE_fwd")) };
        let client = daemon::ensure_daemon(&paths, &project, spawn).await?;
        let ines = ops::ensure_principal(&client.graph, "ines", "Ines", PrincipalKind::Human, None).await?;
        Ok(Simulator { client, ines, checkout, paths, _root: root })
    }

    /// What `fwd --format <format> <args>`, run in the project's checkout, prints for Ines.
    fn printed(&self, format: &str, args: &[&str]) -> Result<String> {
        let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_fwd"));
        command
            .args(["--project", "simulator", "--as", "ines", "--format", format])
            .args(args)
            .current_dir(&self.checkout)
            .env("FWD_RUNTIME_DIR", &self.paths.runtime_dir)
            .env("FWD_DATA_DIR", &self.paths.data_dir);
        for name in environment::OF_THE_CALLER {
            command.env_remove(name);
        }
        let out = command.output()?;
        if !out.status.success() {
            return Err(anyhow!("fwd {} failed: {}", args.join(" "), String::from_utf8_lossy(&out.stderr)));
        }
        Ok(String::from_utf8(out.stdout)?)
    }

    /// The JSON `fwd <args>` prints for Ines.
    fn json(&self, args: &[&str]) -> Result<Value> {
        Ok(serde_json::from_str(&self.printed("json", args)?)?)
    }

    /// What `fwd <args>`, a command that makes a message, printed of the message it made.
    fn made(&self, args: &[&str]) -> Result<Value> {
        Ok(self.json(args)?["record"].clone())
    }

    /// An id that `record` had before it was renumbered, recorded as the move that renumbers records
    /// writes it.
    async fn former_id_of(&self, record: EntityId) -> Result<EntityId> {
        let former = EntityId::random();
        let trx = self.client.graph.begin();
        trx.create(&FormerId { project: self.client.graph.project(), former: former.to_base64(), record }).await?;
        trx.commit().await?;
        Ok(former)
    }

    /// A message by `author` on the task `task` that asks Ines `text`, stored as it is given: a post
    /// stores a reference by the id its record has now, and only one written before the record was
    /// renumbered holds the id it had then.
    async fn asked_by_hand(&self, author: EntityId, task: EntityId, text: &str) -> Result<String> {
        let trx = self.client.graph.begin();
        let project = self.client.graph.project();
        let (placement, said, created, routing) = message::by_hand(project, author, fwd_core::now_ms(), text);
        let context = Json::new(json!({"to": self.ines.to_base64()}));
        let routing = MessageRouting { task: Some(Ref::new(task)), context, ..routing };
        let id = trx.create(&(placement, said, created, routing)).await?.0.id().to_base64();
        trx.commit().await?;
        Ok(id)
    }
}

/// `message` less its id and when it was written, which the test does not choose: its id, and what is
/// left.
fn told_apart(message: &Value) -> (String, Value) {
    let mut left = message.clone();
    let id = left["id"].take().as_str().unwrap_or_default().to_string();
    assert!(left["created"].take().as_i64().is_some_and(|created| created > 0), "it says when: {message}");
    (id, left)
}

/// Each command that prints a message prints the same fifteen keys, with a value that is none where the
/// message says nothing of it, and the references its text makes: whom a comment is by, what it says and
/// what it is about; whom a question asks, or that it asks no one in particular; what a reply answers and
/// the thread it is in; when and by whom one was edited; and that one is resolved, which says neither
/// when nor by whom.
#[tokio::test]
async fn a_message_is_printed_with_the_same_keys_whatever_it_says() -> Result<()> {
    let s = Simulator::new().await?;
    let ines = s.ines.to_base64();
    let task = s.made(&["task", "create", "Cap the backoff"])?["id"].as_str().unwrap_or_default().to_string();
    // A message of hers that says `content`, at `priority`, and nothing else.
    let says = |content: &str, priority: &str| {
        json!({
            "id": null, "author": ines, "created": null, "content": content, "priority": priority,
            "status": "active", "task": null, "anchor": null, "scope": null, "decision": null,
            "reply_to": null, "thread": null, "context": {}, "edited": null, "edited_by": null,
            "references": [],
        })
    };
    let with = |mut message: Value, given: Value| {
        for (key, value) in given.as_object().into_iter().flatten() {
            message[key] = value.clone();
        }
        message
    };

    let (comment, printed) = told_apart(&s.made(&["comment", &task, "Double the delay."])?);
    let of_the_comment = with(says("Double the delay.", "next"), json!({"task": task}));
    assert_eq!(printed, of_the_comment, "a comment");
    let (_, printed) = told_apart(&s.made(&["ask", "--to", "ines", "Is the retry capped?"])?);
    assert_eq!(printed, with(says("Is the retry capped?", "next"), json!({"context": {"to": ines}})), "of a person");
    let (question, printed) = told_apart(&s.made(&["ask", "Is the backof doubled?"])?);
    let of_no_one = with(says("Is the backof doubled?", "now"), json!({"context": {"asks": "project"}}));
    assert_eq!(printed, of_no_one, "of no one in particular");
    // Made through the client: `fwd scope create` would place the scope on the branch the test runs on,
    // and every later command would find itself in it.
    let scope = CreateScope { title: "Replication".into(), ..Default::default() };
    let scope = ops::create_scope(&s.client.graph, s.ines, scope).await?.to_base64();
    let ruling = CreateDecision { title: "Two seconds at most".into(), ..Default::default() };
    let ruling = ops::create_decision(&s.client.graph, s.ines, ruling).await?.to_base64();
    let lines = highlight::whole_file(&s.client.graph, s.ines).await?.to_base64();
    for (key, on) in [("scope", &scope), ("decision", &ruling), ("anchor", &lines)] {
        let (_, printed) = told_apart(&s.made(&["comment", on, "Is it settled?"])?);
        let mut of_it = says("Is it settled?", "next");
        of_it[key] = json!(on);
        assert_eq!(printed, of_it, "a comment on a {key}");
    }
    let (_, printed) = told_apart(&s.made(&["--scope", &scope, "ask", "Who replays the log?"])?);
    let context = json!({"context": {"asks": "project", "asks_scope": scope, "written_in": scope}});
    assert_eq!(printed, with(says("Who replays the log?", "now"), context), "of a scope");
    let (reply, printed) = told_apart(&s.made(&["reply", &comment, "At two seconds."])?);
    let answering = json!({"task": task, "reply_to": comment, "thread": comment});
    assert_eq!(printed, with(says("At two seconds.", "next"), answering), "a reply, on what it answers is on");
    let (_, printed) = told_apart(&s.made(&["reply", &reply, "And doubled."])?);
    let answering = json!({"task": task, "reply_to": reply, "thread": comment});
    assert_eq!(printed, with(says("And doubled.", "next"), answering), "a reply to a reply, in the one thread");

    let (id, printed) = told_apart(&s.json(&["message", "edit", &question, "Is the backoff doubled?"])?);
    let edited = printed["edited"].as_i64().ok_or_else(|| anyhow!("it says when it was edited: {printed}"))?;
    let after = with(of_no_one, json!({"content": "Is the backoff doubled?", "edited": edited, "edited_by": ines}));
    assert_eq!((id, &printed), (question.clone(), &after), "edited");
    let (id, printed) = told_apart(&s.json(&["message", "resolve", &question])?);
    let resolved = with(after, json!({"status": "resolved"}));
    assert_eq!((id, printed), (question.clone(), with(resolved.clone(), json!({"checked_steps": []}))), "resolved");
    assert_eq!(told_apart(&s.json(&["message", "show", &question])?).1, resolved, "as it is shown");
    let listed = s.json(&["message", "list", "--on", &task])?;
    assert_eq!(listed.as_array().map(Vec::len), Some(3), "the comment and its thread: {listed}");
    assert_eq!(told_apart(&listed[0]), (comment, of_the_comment), "as it is listed");
    Ok(())
}

/// `fwd message list --open` leaves out what is resolved and nothing else, and a message forwarded wants
/// a look as soon as it did.
#[tokio::test]
async fn the_open_messages_are_listed_and_a_forward_is_as_urgent_as_what_it_forwards() -> Result<()> {
    let s = Simulator::new().await?;
    let task = told_apart(&s.made(&["task", "create", "Cap the backoff"])?).0;
    let made = |args: &[&str]| -> Result<(String, Value)> { Ok(told_apart(&s.made(args)?)) };
    let (now, _) = made(&["comment", &task, "The page is down.", "--priority", "now"])?;
    let (later, _) = made(&["comment", &task, "Rename it one day.", "--priority", "later"])?;
    for (forwarded, priority) in [(&now, "now"), (&later, "later")] {
        let (_, printed) = made(&["forward", forwarded, "--to", "ines"])?;
        assert_eq!((&printed["reply_to"], &printed["priority"]), (&json!(forwarded), &json!(priority)));
    }
    s.json(&["message", "resolve", &now])?;
    let ids = |listed: Value| -> Vec<String> {
        listed.as_array().into_iter().flatten().map(|message| told_apart(message).0).collect()
    };
    let mut open = ids(s.json(&["message", "list", "--on", &task])?);
    assert_eq!(open.len(), 4, "two comments and a forward of each");
    open.retain(|id| *id != now);
    assert_eq!(ids(s.json(&["message", "list", "--on", &task, "--open"])?), open);
    Ok(())
}

/// Resolving the first thread on lines that are a step of a task checks the step, and says of which task.
#[tokio::test]
async fn resolving_the_thread_of_a_step_names_the_task_whose_step_it_checks() -> Result<()> {
    let s = Simulator::new().await?;
    let (task, _) = told_apart(&s.made(&["task", "create", "Cap the backoff"])?);
    let lines = highlight::whole_file(&s.client.graph, s.ines).await?.to_base64();
    s.json(&["step", "add", &task, &lines])?;
    let (thread, _) = told_apart(&s.made(&["comment", &lines, "Double it here."])?);
    let checked = &s.json(&["message", "resolve", &thread])?["checked_steps"][0];
    let named = (&checked["checked"], &checked["task"], &checked["task_title"]);
    assert_eq!(named, (&json!(true), &json!(task), &json!("Cap the backoff")));
    Ok(())
}

/// A client that holds a message hears the edit that first gives it `Edited`, made by someone else, and
/// finds then, with no wait and though its node never used the component, that the message carries it and
/// who edited it. So a page draws a message again that it drew before anyone edited it
/// (`message_row::last_edit` in crates/fwd-web).
#[tokio::test]
async fn a_client_that_holds_a_message_hears_its_first_edit_and_finds_it_with_no_wait() -> Result<()> {
    let s = Simulator::new().await?;
    let graph = &s.client.graph;
    let id = s.made(&["ask", "--to", "ines", "Is the backof doubled?"])?["id"].as_str().unwrap_or_default().to_string();
    let held = graph.query_all::<(PlacementView, MessageParts)>()?;
    held.wait_durable_answered().await?;
    let (message, _) = held.peek().pop().ok_or_else(|| anyhow!("the client holds no message"))?;
    let unedited = message.cast::<EditedView>().expect_err("no one has edited it");
    assert!(matches!(unedited, RetrievalError::MissingComponent { .. }), "{unedited:?}");

    let (tx, mut heard) = tokio::sync::mpsc::unbounded_channel();
    let _hearing = message.subscribe(move |message: PlacementView| {
        let edited = message.cast::<EditedView>().ok().and_then(|edited| messages::last_edit(&edited).ok());
        let _ = tx.send(edited.and_then(|(_, by)| by));
    });
    s.json(&["message", "edit", &id, "Is the backoff doubled?"])?;
    // The minute only detects a change that never comes.
    assert_eq!(tokio::time::timeout(Duration::from_secs(60), heard.recv()).await?, Some(Some(s.ines)));
    Ok(())
}

/// `fwd message list` lists messages by when each was written, and those of one millisecond by their ids,
/// all of the project's and those on one record.
#[tokio::test]
async fn messages_written_in_one_millisecond_are_listed_by_their_ids() -> Result<()> {
    let s = Simulator::new().await?;
    let graph = &s.client.graph;
    let task = s.made(&["task", "create", "Cap the backoff"])?["id"].as_str().unwrap_or_default().to_string();
    let written = async |at: i64| -> Result<EntityId> {
        let (placement, said, created, routing) = message::by_hand(graph.project(), s.ines, at, "Yes.");
        let routing = MessageRouting { task: Some(Ref::new(task.parse()?)), ..routing };
        let trx = graph.begin();
        let id = trx.create(&(placement, said, created, routing)).await?.0.id();
        trx.commit().await?;
        Ok(id)
    };
    let last = written(9).await?;
    // As many as it takes for their ids to come in another order than the ids' texts, by which the
    // daemon's store happens to hand records out: a list that left the tie to the store would then show it.
    let mut alike: Vec<EntityId> = Vec::new();
    while alike.len() < 6 || alike.is_sorted_by_key(|id| id.to_base64()) {
        alike.push(written(1).await?);
        alike.sort();
    }
    let expected: Vec<String> = alike.iter().chain([&last]).map(EntityId::to_base64).collect();
    for args in [&["message", "list"][..], &["message", "list", "--on", &task]] {
        let listed = s.json(args)?;
        let ids: Vec<&str> = listed.as_array().into_iter().flatten().filter_map(|m| m["id"].as_str()).collect();
        assert_eq!(ids, expected, "{args:?}");
    }
    Ok(())
}

/// A text written before its records were renumbered names them by the ids they had then. It prints with
/// each record's name all the same, for a person and in what a hook gives an agent, beside a reference by
/// the present id; and the short id an agent is given is the present one.
#[tokio::test]
async fn a_message_that_names_a_record_by_a_former_id_prints_its_name_and_its_present_id() -> Result<()> {
    let s = Simulator::new().await?;
    let graph = &s.client.graph;
    let alice = ops::add_principal(graph, "impl-alice", Some(AgentRole::Implementer), None, None, None, None).await?;
    let task: EntityId = told_apart(&s.made(&["task", "create", "Retry on disconnect"])?).0.parse()?;
    let file = highlight::whole_file(graph, s.ines).await?;
    let (was_task, was_file) = (s.former_id_of(task).await?, s.former_id_of(file).await?);
    let text = format!("Is [[{was_task}]] done? [[{task}]] changes [[{was_file}@worktree]].");
    let asked = s.asked_by_hand(alice, task, &text).await?;

    let for_people = "Is [Retry on disconnect] done? [Retry on disconnect] changes [src/net/ws.rs on disk].";
    let id = task.to_base64();
    for args in [&["message", "show", &asked][..], &["task", "show", &id, "--include", "messages"]] {
        let printed = s.printed("text", args)?;
        assert!(printed.contains(for_people), "{args:?}: {printed}");
    }

    // The daemon's routing tells Ines of the question a moment after it is asked.
    let deadline = Instant::now() + Duration::from_secs(60);
    while s.json(&["inbox", "--unread"])?.as_array().is_none_or(Vec::is_empty) {
        assert!(Instant::now() < deadline, "Ines was not told of the question");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let popped = s.printed("hook", &["inbox", "pop"])?;
    let (task, file) = (&id[..8], &file.to_base64()[..8]);
    let for_an_agent = format!(
        "Is [Retry on disconnect]({task}) done? [Retry on disconnect]({task}) changes [src/net/ws.rs on disk]({file})."
    );
    assert!(popped.contains(&for_an_agent), "{popped}");
    Ok(())
}

/// An edit that gives a message the text it has writes nothing, also where that text was written before
/// its records were renumbered: typed with the ids they had then, whole or by their start, or with those
/// they have now, it leaves the text as it is stored and no mark of an edit. One that changes a word is
/// written, each record by the id it has now, and says by whom.
#[tokio::test]
async fn an_edit_that_changes_nothing_writes_nothing_where_the_text_names_a_record_by_a_former_id() -> Result<()> {
    let s = Simulator::new().await?;
    let task: EntityId = told_apart(&s.made(&["task", "create", "Retry on disconnect"])?).0.parse()?;
    let file = highlight::whole_file(&s.client.graph, s.ines).await?;
    let (was_task, was_file) = (s.former_id_of(task).await?, s.former_id_of(file).await?);
    let text = format!("Is [[{was_task}]] in [[{was_file}@worktree]]?");
    let asked = s.asked_by_hand(s.ines, task, &text).await?;
    let before = s.json(&["message", "show", &asked])?;
    assert_eq!((&before["content"], &before["edited"]), (&json!(text), &Value::Null));

    let by_starts = |task: EntityId, file: EntityId| {
        format!("Is [[{}]] in [[{}@worktree]]?", &task.to_base64()[..8], &file.to_base64()[..8])
    };
    let (by_former_starts, by_present_starts) = (by_starts(was_task, was_file), by_starts(task, file));
    for typed in [&text, &by_former_starts, &by_present_starts] {
        s.json(&["message", "edit", &asked, typed])?;
        assert_eq!(s.json(&["message", "show", &asked])?, before, "typed as {typed}");
    }

    s.json(&["message", "edit", &asked, &text.replacen("Is", "Was", 1)])?;
    let after = s.json(&["message", "show", &asked])?;
    assert_eq!(after["content"], json!(format!("Was [[{task}]] in [[{file}@worktree]]?")));
    assert!(after["edited"].is_i64(), "it says when it was edited: {after}");
    assert_eq!(after["edited_by"], json!(s.ines.to_base64()));
    Ok(())
}
