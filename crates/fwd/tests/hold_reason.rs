//! The reason a task is on hold for, as the CLI takes and prints it: the comment that keeps it, named
//! for people as a message's text is, what refuses a hold without one, and a comment of a hold that
//! does not read, which fails the command that would print the reason, but not a hold or an amendment,
//! which are answered as made. And the comment a migration made of such a reason, whose author may
//! never have written it: every command that prints it with its author says that it was carried over.
//! Each test runs the CLI against a scratch daemon of its own.

#[path = "common/checkout.rs"]
mod checkout;
#[path = "../../fwd-core/tests/common/message.rs"]
mod message;
#[path = "../../fwd-core/tests/common/unreadable_message.rs"]
mod unreadable_message;

use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::property::{Json, Ref};
use ankurah::EntityId;
use anyhow::{anyhow, Result};
use checkout::Checkout;
use fwd_core::daemon::{self, Autostart, Client};
use fwd_core::hold::HELD;
use fwd_core::messages::MessageParts;
use fwd_core::model::{MessageRouting, Migrated, PlacementView, TaskParts, TaskView};
use fwd_core::ops::MOVE_KEY;
use fwd_core::project::{NamedProject, Paths};
use serde_json::{json, Value};

impl Checkout {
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
    let s = Checkout::new("reason")?;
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

/// A comment of a hold that does not read fails each command that would print its reason, and none of
/// them prints the task as on hold for no reason; `fwd context`, which counts the tasks on hold and
/// gives no reason, still answers.
#[tokio::test]
async fn a_comment_of_a_hold_that_does_not_read_fails_the_command_that_would_give_the_reason() -> Result<()> {
    let s = Checkout::new("reason")?;
    let task = s.made(&["task", "create", "Draw the panel"])?;
    s.json(&["task", "assign", &task, "tester"])?;
    s.json(&["task", "hold", &task, "--reason", "waits for the review"])?;
    let client = s.client().await?;
    let trx = client.node.context_async(DEFAULT_CONTEXT).await?.begin();
    let unread = unreadable_message::on_task(client.graph.project(), task.parse()?, s.tester()?, 1, "waits for a name");
    trx.create(&unread).await?;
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

/// A hold and an amendment are answered as made where a comment that does not read keeps the task from
/// being read back: the command succeeds with the task's id, and says beside it that the change was made,
/// and what running it again would do: the hold would give the task a second comment, and an amendment that
/// appends would append its text twice. One that sets a title anew would change nothing, and says nothing.
#[tokio::test]
async fn a_change_to_a_task_that_cannot_be_read_back_is_answered_as_made() -> Result<()> {
    let s = Checkout::new("reason")?;
    let task = s.made(&["task", "create", "Draw the panel", "--why", "People ask for it."])?;
    let id: EntityId = task.parse()?;
    let client = s.client().await?;
    let trx = client.node.context_async(DEFAULT_CONTEXT).await?.begin();
    trx.create(&unreadable_message::on_task(client.graph.project(), id, s.tester()?, 1, "Draw it twice.")).await?;
    trx.commit().await?;

    let twice = "; running this command again would append its text twice\n";
    for (args, done, again) in [
        (
            ["task", "hold", &task, "--reason", "waits for the review"],
            "put on hold",
            "; running this command again would add a second comment of the hold\n",
        ),
        (["task", "amend", &task, "--why-append", "Twice a week."], "amended", twice),
        (["task", "amend", &task, "--done-when-append", "It is drawn."], "amended", twice),
        (["task", "amend", &task, "--title", "Draw the side panel"], "amended", ")\n"),
    ] {
        let out = s.output("json", &args)?;
        let said = String::from_utf8(out.stderr)?;
        assert!(out.status.success(), "{args:?}: {said}");
        assert_eq!(serde_json::from_slice::<Value>(&out.stdout)?, json!({ "id": task }), "{args:?}");
        let made =
            format!("NOTE: the task {} was {done}, but it could not be read back (why the task {task}", short(&task));
        assert!(said.starts_with(&made), "{args:?}: {said}");
        assert!(said.ends_with(again), "{args:?}: {said}");
        assert_eq!(said.contains("again"), again != ")\n", "{args:?}: {said}");
    }
    let mut comments = Vec::new();
    for (_, (said, ..)) in client.graph.messages_about::<(PlacementView, MessageParts)>("task", id).await? {
        comments.push(said.content()?.to_string());
    }
    comments.sort();
    assert_eq!(comments, ["Draw it twice.", "waits for the review"]);
    let (_, (_, _, why, ..)): (TaskView, TaskParts) = client.graph.get(id).await?;
    assert_eq!(why.reason()?.to_string(), "People ask for it.\n\nTwice a week.");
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
    let s = Checkout::new("reason")?;
    let task = s.made(&["task", "create", "Draw the panel"])?;
    let remark = s.made(&["comment", &task, "Draw it twice."])?;
    s.json(&["task", "hold", &task, "--reason", "for a reason a later comment gives"])?;
    let shown = s.json(&["task", "show", &task, "--include", "messages"])?;
    let held = shown["messages"][1]["id"].as_str().ok_or_else(|| anyhow!("no comment of the hold in {shown}"))?;
    let client = s.client().await?;
    let graph = &client.graph;
    let trx = graph.begin();
    let (placement, said, written, routing) = message::by_hand(graph.project(), s.tester()?, i64::MAX, TYPED);
    let context = Json::new(json!({ MOVE_KEY: HELD }));
    let routing = MessageRouting { task: Some(Ref::new(task.parse()?)), context, ..routing };
    let mark = Migrated { migration: MIGRATION.into() };
    let carried = trx.create(&(placement, said, written, routing, mark)).await?.0.id().to_base64();
    trx.commit().await?;

    // Each message as it is printed: its id and what it says of the migration, which is nothing where
    // there is no key.
    let marks = |messages: &Value| -> Vec<(String, Option<Value>)> {
        let messages = messages.as_array().into_iter().flatten();
        messages.map(|m| (m["id"].as_str().unwrap_or_default().to_string(), m.get("migrated").cloned())).collect()
    };
    let expected = vec![(remark.clone(), None), (held.to_string(), None), (carried.clone(), Some(json!(MIGRATION)))];
    let shown = s.json(&["task", "show", &task, "--include", "messages"])?;
    assert_eq!(shown["hold_reason"], json!(TYPED));
    assert_eq!(marks(&shown["messages"]), expected);
    let text = s.text(&["task", "show", &task, "--include", "messages"])?;
    assert!(text.contains(&format!(" · hold: {TYPED}\n")), "the reason, with no author, says no more: {text}");
    assert!(text.contains(&format!("\n  @tester, carried over at the migration (id {}, ", short(&carried))), "{text}");
    assert!(text.contains(&format!("\n  @tester (id {}, ", short(&remark))), "{text}");

    // Released, it is ready, and so the next task.
    s.json(&["task", "release", &task])?;
    assert_eq!(marks(&s.json(&["task", "next"])?["messages"]), expected);
    assert_eq!(marks(&s.json(&["task", "explain", &task])?["messages"]), expected);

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
