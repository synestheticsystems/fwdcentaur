//! How soon a question wants its answer, as `fwd ask` files it and `fwd message priority` sets it
//! afterwards: what `ask` stores and says when it is given no `--priority`, by whom it asks, and who
//! `message priority` takes a new one from, by the question's id or by that of the notification that
//! told of it. Each test runs the CLI against a scratch daemon of its own.

#[path = "common/checkout.rs"]
mod checkout;

use anyhow::{anyhow, Result};
use checkout::Checkout;
use fwd_core::anchoring::git;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Output;
use std::time::{Duration, Instant};

/// The Claude Code session `lead-b` works in, whose view a test reads.
const SESSION: &str = "5e55104a-0000-4000-8000-000000000312";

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
        succeeded(args, self.checkout.command("json", args).current_dir(root).output()?)
    }

    /// The JSON `fwd <args>`, which must succeed, prints to the own thread of [`SESSION`].
    fn json_in_session(&self, args: &[&str]) -> Result<Value> {
        let mut command = self.checkout.command("json", args);
        command.env("FWD_CLAUDE_SESSION", SESSION).env("FWD_CLAUDE_AGENT", "main");
        succeeded(args, command.output()?)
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

    /// The question `lead-a` files with `args`: its id, its priority, and what `fwd ask` says beside it.
    /// The command logs nothing, so that what stands on standard error is what fwd says there, which
    /// the tests compare whole, and never a warning of a library's on a loaded machine.
    fn filed(&self, args: &[&str]) -> Result<(String, String, String)> {
        let ask = [&["--as", "lead-a", "ask"][..], args].concat();
        let out = self.checkout.command("json", &ask).env("RUST_LOG", "off").output()?;
        let beside = String::from_utf8(out.stderr)?;
        if !out.status.success() {
            return Err(anyhow!("fwd {} failed: {beside}", ask.join(" ")));
        }
        let made: Value = serde_json::from_slice(&out.stdout)?;
        let field = |name: &str| made["record"][name].as_str().unwrap_or_default().to_string();
        Ok((field("id"), field("priority"), beside))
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

/// The JSON that `fwd <args>`, which ended as `out` says and must have succeeded, printed.
fn succeeded(args: &[&str], out: Output) -> Result<Value> {
    if !out.status.success() {
        return Err(anyhow!("fwd {} failed: {}", args.join(" "), String::from_utf8_lossy(&out.stderr)));
    }
    Ok(serde_json::from_slice(&out.stdout)?)
}

/// A question to a person filed with no `--priority` is wanted soon, and one line beside the answer
/// says so, names the two other choices and how to make one for this question, and the view of the
/// asker's session is given it as `next`. One given a priority keeps it and says nothing.
#[test]
fn a_question_to_a_person_is_wanted_soon_unless_said_and_says_so_in_one_line() -> Result<()> {
    let w = Widgets::new()?;
    let (id, priority, beside) = w.filed(&["--to", "@tester", "Which size of widget ships first?"])?;
    assert_eq!(priority, "next");
    assert_eq!(
        beside,
        format!(
            "fwd: no --priority was given, so this question was filed as wanted soon (next): give --priority now if it blocks your work, or --priority later if it can wait; `fwd message priority {} now` changes this one\n",
            &id[..8]
        )
    );
    for given in ["now", "next", "later"] {
        let (_, priority, beside) = w.filed(&["--to", "@tester", "--priority", given, "Which colours?"])?;
        assert_eq!((priority.as_str(), beside.as_str()), (given, ""));
    }

    w.json_in_session(&["principal", "add", "lead-b", "--role", "lead"])?;
    w.json_in_session(&["ask", "--to", "@tester", "Which colours do we offer?"])?;
    let document = w.json(&["session", "view", SESSION])?;
    let waiting = document["principals"][0]["sections"]
        .as_array()
        .and_then(|sections| sections.iter().find(|section| section["section"] == "waits_on_you"))
        .ok_or_else(|| anyhow!("no Waiting On You in {document}"))?;
    let rows: Vec<_> = waiting["records"].as_array().into_iter().flatten().collect();
    assert_eq!(rows.len(), 1, "{document}");
    assert_eq!((&rows[0]["priority"], &waiting["blockers"]), (&Value::from("next"), &Value::from(0)));
    Ok(())
}

/// A question to an agent, or to no one in particular, filed with no `--priority` wants its answer
/// now, and nothing is said of its priority: only, of one asked of no one while no triage agent
/// answers, that it waits.
#[test]
fn a_question_to_an_agent_or_to_no_one_wants_its_answer_now_unless_said() -> Result<()> {
    let w = Widgets::new()?;
    let (_, priority, beside) = w.filed(&["--to", "impl-a", "Can you take the small widget?"])?;
    assert_eq!((priority.as_str(), beside.as_str()), ("now", ""));
    let (_, priority, beside) = w.filed(&["Who reviews the small widget?"])?;
    assert_eq!(priority, "now");
    let waits = "fwd: this question waits, asked of the project, until an agent serves it or the whole project";
    assert!(beside.starts_with(waits) && !beside.contains("priority"), "{beside}");
    Ok(())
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
