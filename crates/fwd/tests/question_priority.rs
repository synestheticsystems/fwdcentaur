//! How soon a question wants its answer, as `fwd message priority` sets it once it is asked: whom the
//! command takes a new priority from, by the question's id or by that of the notification that told of
//! it. Each test runs the CLI against a scratch daemon of its own.

#[path = "common/checkout.rs"]
mod checkout;

use anyhow::{anyhow, Result};
use checkout::Checkout;
use fwd_core::anchoring::git;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The project widgets, which the person `tester` joined and the agents `lead-a` and `impl-a` named
/// themselves in.
struct Widgets {
    checkout: Checkout,
}

impl Widgets {
    fn new() -> Result<Widgets> {
        let checkout = Checkout::new("widgets")?;
        checkout.json(&["--as", "lead-a", "principal", "add", "lead-a", "--role", "lead"])?;
        checkout.json(&["--as", "impl-a", "principal", "add", "impl-a", "--role", "implementer"])?;
        Ok(Widgets { checkout })
    }

    /// The JSON `fwd <args>` prints in the checkout of widgets.
    fn json(&self, args: &[&str]) -> Result<Value> {
        self.checkout.json(args)
    }

    /// The JSON `fwd <args>`, which must succeed, prints in the checkout `root` of another project.
    fn json_in(&self, root: &Path, args: &[&str]) -> Result<Value> {
        let out = self.checkout.command("json", args).current_dir(root).output()?;
        if !out.status.success() {
            return Err(anyhow!("fwd {} failed: {}", args.join(" "), String::from_utf8_lossy(&out.stderr)));
        }
        Ok(serde_json::from_slice(&out.stdout)?)
    }

    /// A checkout of its own for a second project, `name`, of the same daemon, which `tester` joins too.
    fn second_project(&self, name: &str) -> Result<PathBuf> {
        let root = self.checkout.dir.path().join(name);
        std::fs::create_dir_all(&root)?;
        git(&root, &["init", "-q", "-b", "main"])?;
        git(&root, &["remote", "add", "origin", &format!("git@example.com:t/{name}.git")])?;
        self.json_in(&root, &["init", "--name", name, "--handle", "tester"])?;
        Ok(root)
    }

    /// The id of the question `lead-a` asks with `args`.
    fn asked(&self, args: &[&str]) -> Result<String> {
        self.checkout.made(&[&["--as", "lead-a", "ask"][..], args].concat())
    }

    /// The notification in the person's inbox that tells them of `question`, once the daemon has
    /// made it.
    fn told_of(&self, question: &str) -> Result<Value> {
        let until = Instant::now() + Duration::from_secs(60);
        loop {
            let inbox = self.json(&["inbox"])?;
            let told = inbox.as_array().into_iter().flatten().find(|n| n["originator"]["message_id"] == question);
            match told {
                Some(told) => return Ok(told.clone()),
                None if Instant::now() > until => return Err(anyhow!("no notification of {question}: {inbox}")),
                None => std::thread::sleep(Duration::from_millis(100)),
            }
        }
    }
}

/// `fwd message priority` sets a question's priority for its asker and for the person it asks, by
/// the start of its id, and prints the question, or as text its id and its new priority; another
/// agent is refused and told who may, and the question keeps the priority it had.
#[test]
fn message_priority_is_the_askers_and_the_askeds_to_set() -> Result<()> {
    let w = Widgets::new()?;
    let id = w.asked(&["--to", "@tester", "--priority", "later", "Which size of widget ships first?"])?;
    let set = |by: &[&str], priority: &str| w.json(&[by, &["message", "priority", &id[..8], priority]].concat());
    let blocking = set(&["--as", "lead-a"], "now")?;
    assert_eq!((blocking["id"].as_str(), &blocking["priority"]), (Some(id.as_str()), &Value::from("now")));
    let as_text = w.checkout.text(&["message", "priority", &id, "later"])?;
    assert_eq!(as_text, format!("{id} wants its answer later\n"));
    assert_eq!(w.json(&["message", "show", &id])?["priority"], "later");
    assert_eq!(set(&[], "next")?["priority"], "next", "the person it asks");

    let refused = w.checkout.output("json", &["--as", "impl-a", "message", "priority", &id, "later"])?;
    assert_eq!(refused.status.code(), Some(1));
    let why = String::from_utf8(refused.stderr)?;
    assert!(why.contains("@lead-a asked this one, and it asks @tester"), "{why}");
    assert_eq!(w.json(&["message", "show", &id])?["priority"], "next");
    Ok(())
}

/// Given the id of the notification that told the person of a question, `fwd message priority` sets
/// the question behind it and leaves the notification unread, with the question's new priority. So
/// it does from another project's checkout, and once the question has moved to another project with
/// its task, where the notification does not follow it; the question's own id sets it there too.
#[test]
fn a_notifications_id_sets_the_question_behind_it_wherever_the_question_is() -> Result<()> {
    let w = Widgets::new()?;
    let task = w.checkout.made(&["task", "create", "Ship the small widget"])?;
    let question = w.asked(&["--to", "@tester", "--priority", "next", "--about", &task, "Which size ships first?"])?;
    let told = w.told_of(&question)?["id"].as_str().unwrap_or_default().to_string();
    let set = |priority: &str| w.json(&["message", "priority", &told, priority]);
    let listed = || -> Result<(Value, Value)> {
        let told = w.told_of(&question)?;
        Ok((told["status"].clone(), told["priority"].clone()))
    };
    let blocking = set("now")?;
    assert_eq!((&blocking["id"], &blocking["priority"]), (&Value::from(question.as_str()), &Value::from("now")));
    assert_eq!(listed()?, ("unread".into(), "now".into()));

    let gadgets = w.second_project("gadgets")?;
    let soon = w.json_in(&gadgets, &["message", "priority", &told, "next"])?;
    assert_eq!((&soon["id"], &soon["priority"]), (&Value::from(question.as_str()), &Value::from("next")));
    assert_eq!(listed()?, ("unread".into(), "next".into()));

    w.json(&["task", "move", "--to", "gadgets", &task])?;
    let moved = set("later")?;
    assert_eq!((&moved["id"], &moved["priority"]), (&Value::from(question.as_str()), &Value::from("later")));
    assert_eq!(moved["project"], "gadgets", "the question is read back where it is");
    assert_eq!(listed()?, ("unread".into(), "later".into()));

    w.json(&["message", "priority", &question, "now"])?;
    assert_eq!(w.json_in(&gadgets, &["message", "show", &question])?["priority"], "now");
    assert_eq!(listed()?, ("unread".into(), "now".into()));
    Ok(())
}
