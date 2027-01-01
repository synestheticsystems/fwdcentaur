//! `fwd session fading` through the CLI, against a scratch daemon of the test's own, in a project that the
//! person `tester` made, with the agents of one session: whose things it lists, by which names of a session,
//! and whom it refuses; and that no command that reads a session changes a record for how old what it holds
//! is. What a use is, and the ages at which a thing fades, are held in the core (fwd-core, tests/fading).

#[path = "common/checkout.rs"]
mod checkout;
#[path = "common/clock.rs"]
mod clock;

use anyhow::{anyhow, Result};
use checkout::Checkout;
use clock::early_in_an_hour;
use fwd_core::active_hours;
use fwd_core::model::{AgentRole, SessionConversation};
use fwd_core::ops;
use fwd_core::project_graph::ProjectGraph;
use fwd_core::subject::Agent as Subject;
use rusqlite::Connection;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::process::{Command, Output, Stdio};

const HOUR: i64 = 3_600_000;

/// The session and the agent that the fwd plugin stamps a command with; none for a person's.
type Agent = Option<(&'static str, &'static str)>;

const LEAD: Agent = Some(("s1", "main"));
const SAM: Agent = Some(("s1", "a1"));
const PERSON: Agent = None;

fn command(project: &Checkout, agent: Agent, format: &str, args: &[&str]) -> Command {
    let mut command = project.command(format, args);
    if let Some((session, agent)) = agent {
        command.env("FWD_CLAUDE_SESSION", session).env("FWD_CLAUDE_AGENT", agent);
    }
    command.stdin(Stdio::null());
    command
}

/// What `fwd <args>` printed and said as `agent` runs it, which must succeed.
fn succeeded(project: &Checkout, agent: Agent, format: &str, args: &[&str]) -> Result<Output> {
    let out = command(project, agent, format, args).output()?;
    match out.status.success() {
        true => Ok(out),
        false => Err(anyhow!("fwd {} failed: {}", args.join(" "), String::from_utf8_lossy(&out.stderr))),
    }
}

fn json_as(project: &Checkout, agent: Agent, args: &[&str]) -> Result<Value> {
    Ok(serde_json::from_slice(&succeeded(project, agent, "json", args)?.stdout)?)
}

/// The id of what `fwd <args>` made as `agent` ran it.
fn made(project: &Checkout, agent: Agent, args: &[&str]) -> Result<String> {
    let made = json_as(project, agent, args)?;
    Ok(made["record"]["id"].as_str().ok_or_else(|| anyhow!("no id under record in {made}"))?.to_string())
}

/// What `fwd <args>` says as it refuses `agent`.
fn refused(project: &Checkout, agent: Agent, args: &[&str]) -> Result<String> {
    let out = command(project, agent, "json", args).output()?;
    assert!(!out.status.success(), "fwd {} was let through", args.join(" "));
    Ok(String::from_utf8(out.stderr)?)
}

/// What the agents of the session `s1` hold, by id.
struct Held {
    asked: String,
    started: String,
    waiting: String,
    intention: String,
    memory: String,
}

/// The project of a session whose own thread is lead-ines and whose subagent is impl-sam, which hold between them
/// one thing of each kind, each come to them in this hour.
fn in_use() -> Result<(Checkout, Held)> {
    let project = Checkout::new("fading")?;
    for (agent, name, role) in [(LEAD, "lead-ines", "lead"), (SAM, "impl-sam", "implementer")] {
        succeeded(&project, agent, "json", &["principal", "add", name, "--role", role])?;
    }
    let asked = made(&project, LEAD, &["ask", "Is the retry capped?", "--to", "tester"])?;
    let started = made(&project, PERSON, &["task", "create", "Cap the backoff"])?;
    succeeded(&project, SAM, "json", &["task", "start", &started])?;
    succeeded(&project, PERSON, "json", &["comment", &started, "By Friday."])?;
    let waiting = made(&project, PERSON, &["task", "create", "Log each retry"])?;
    succeeded(&project, LEAD, "json", &["task", "assign", &waiting, "lead-ines"])?;
    let intention = made(&project, PERSON, &["intention", "create", "Readers keep their place", "--words", ""])?;
    succeeded(&project, LEAD, "json", &["intention", "assign", &intention])?;
    let learned = ["memory", "create", "Reads alone are retried", "--why", "a write was made twice"];
    let memory = made(&project, SAM, &learned)?;
    Ok((project, Held { asked, started, waiting, intention, memory }))
}

/// `hours` active hours of the session `s1`, each after this one.
async fn works_on(graph: &ProjectGraph, hours: i64) -> Result<()> {
    let lead = Subject::read("claude-code:s1/main").expect("an agent's subject");
    for hour in 1..=hours {
        active_hours::open(graph, lead.session(), fwd_core::now_ms() + hour * HOUR).await?;
    }
    Ok(())
}

/// An agent is given what its whole session holds, each thing once, whichever of the session's agents it is, and the same is
/// printed for whoever names the session, by its key, its full id or a conversation recorded for it, and for a
/// person's command that acts as one of its agents.
#[tokio::test]
async fn what_a_session_holds_is_the_same_by_any_of_its_agents_and_any_of_its_names() -> Result<()> {
    early_in_an_hour();
    let (project, held) = in_use()?;
    let client = project.client().await?;
    works_on(&client.graph, 5).await?;
    let (of, conversation) = (client.graph.project(), "c1".to_string());
    let trx = client.graph.begin();
    trx.create(&SessionConversation { project: of, conversation, session: "s1".into(), first_carried: None }).await?;
    trx.commit().await?;

    let fading = json_as(&project, LEAD, &["session", "fading"])?;
    assert_eq!(fading["session"], "claude-code:s1");
    let things = fading["things"].as_array().expect("a list");
    let answers: BTreeMap<_, _> = things
        .iter()
        .map(|t| (t["id"].as_str().expect("an id"), (t["kind"].clone(), t["fading"].clone(), t["age"].clone())))
        .collect();
    let (age, by_work) = (5, json!("work"));
    let expected = [
        (&held.asked, "question", "stands"),
        (&held.started, "active_task", "fades"),
        (&held.waiting, "waiting_task", "stands"),
        (&held.intention, "intention", "stands"),
        (&held.memory, "memory", "stands"),
    ];
    assert_eq!(things.len(), expected.len(), "{fading}");
    for (id, kind, answer) in expected {
        let age = json!({"active_hours": age, "clock_hours": 0, "given_by": by_work});
        assert_eq!(answers[id.as_str()], (json!(kind), json!(answer), age), "{kind}");
    }

    for (agent, args) in [
        (SAM, &["session", "fading"][..]),
        (PERSON, &["session", "fading", "s1"]),
        (PERSON, &["session", "fading", "claude-code:s1"]),
        (PERSON, &["session", "fading", "c1"]),
        (PERSON, &["--as", "impl-sam", "session", "fading"]),
    ] {
        assert_eq!(json_as(&project, agent, args)?, fading, "{args:?}");
    }
    Ok(())
}

/// Whoever is no agent of a session fwd knows, a person or an agent that has not named itself, is refused
/// where no session is named; and a name that is no one session's, or that of a session no principal was ever
/// bound in, is refused with what it is. By its full id each of several sessions that share a key is read, with
/// what it holds and nothing of the other's.
#[tokio::test]
async fn a_caller_of_no_known_session_and_a_name_of_no_one_session_are_refused() -> Result<()> {
    let project = Checkout::new("fading")?;
    let client = project.client().await?;
    let role = Some(AgentRole::Implementer);
    for (name, subject) in [("impl-sam", "claude-code:s1/main"), ("impl-tide", "kite7:s1/main")] {
        ops::add_principal(&client.graph, name, role, None, None, None, Some(subject)).await?;
    }
    let said = refused(&project, PERSON, &["session", "fading"])?;
    assert!(said.contains("no session is known for whoever runs this command"), "{said}");
    let said = refused(&project, Some(("s2", "main")), &["session", "fading"])?;
    assert!(said.contains("which has not named itself in this project"), "{said}");
    for name in ["s2", "claude-code:s2"] {
        let said = refused(&project, PERSON, &["session", "fading", name])?;
        let never_bound = format!("no fwd principal was ever bound to an agent of the session {name}\n");
        assert!(said.ends_with(&never_bound), "{said}");
    }
    let said = refused(&project, PERSON, &["session", "fading", "s1"])?;
    let several = "Several sessions have the key s1: claude-code:s1, kite7:s1. Name one by its full id.";
    assert!(said.contains(several), "{said}");
    for (name, session) in [("impl-sam", "claude-code:s1"), ("impl-tide", "kite7:s1")] {
        let asked = made(&project, PERSON, &["--as", name, "ask", "Is the retry capped?", "--to", "tester"])?;
        let fading = json_as(&project, PERSON, &["session", "fading", session])?;
        assert_eq!(fading["session"], session);
        let things: Vec<_> = fading["things"].as_array().expect("a list").iter().map(|t| &t["id"]).collect();
        assert_eq!(things, [&json!(asked)], "{session}");
    }
    Ok(())
}

/// Every record of the store but the active hours and those by which the store knows its components, each by
/// its id with its head, the ids of the last events it came from, and its state, so that a change of any
/// component of any record shows.
fn records(project: &Checkout) -> Result<BTreeMap<String, (String, Vec<u8>)>> {
    let store = Connection::open(project.paths().store_path())?;
    let mut read = store.prepare(
        r#"SELECT "id", "head", "state_buffer" FROM "_ankurah_entity" WHERE "id" NOT IN (
            SELECT "id" FROM "activehour" UNION SELECT "id" FROM "_ankurah_model"
            UNION SELECT "id" FROM "_ankurah_property" UNION SELECT "id" FROM "_ankurah_model_property")"#,
    )?;
    let rows = read.query_map([], |row| Ok((row.get(0)?, (row.get(1)?, row.get(2)?))))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// A session that has worked so long since it used anything that all it holds is past every line its kind has
/// is read by every command that reads, as its agents and the person run them, the person's view and the
/// command that says what would fade among them, and no record is changed, made or taken away: nothing is
/// closed, ended, taken off the session or said of a thing for its age.
#[tokio::test]
async fn no_record_changes_for_age_whatever_reads_a_session_past_every_line() -> Result<()> {
    let (project, held) = in_use()?;
    let client = project.client().await?;
    works_on(&client.graph, 30).await?;
    let before = records(&project)?;
    assert!([&held.asked, &held.started, &held.intention, &held.memory].iter().all(|id| before.contains_key(*id)));

    let fading = json_as(&project, LEAD, &["session", "fading"])?;
    let none = json!({"stands": 0, "fades": 0, "forgotten": 0, "not_known": 0});
    for (kind, answer) in
        [("question", "fades"), ("active_task", "fades"), ("intention", "fades"), ("memory", "forgotten")]
    {
        let mut one = none.clone();
        one[answer] = json!(1);
        assert_eq!(fading["counts"][kind], one, "{kind}");
    }
    let reads = [
        &["session", "fading"][..],
        &["session", "fading", "s1"],
        &["session", "view", "s1"],
        &["session", "stop-check"],
        &["context"],
        &["context", "--session", "s1"],
        &["memory", "list"],
        &["memory", "list", "--session"],
        &["memory", "list", "--all"],
        &["memory", "show", &held.memory],
        &["intention", "list"],
        &["intention", "list", "--active"],
        &["intention", "show", &held.intention],
        &["task", "list"],
        &["task", "list", "--mine"],
        &["task", "next"],
        &["task", "show", &held.started],
        &["task", "explain", &held.waiting],
        &["step", "list", &held.started],
        &["relations", &held.started],
        &["message", "list", "--on", &held.started],
        &["message", "show", &held.asked],
        &["inbox"],
        &["watch", "--timeout", "1"],
        &["graph"],
        &["whoami"],
        &["principal", "list", "--all"],
        &["decision", "list"],
        &["scope", "list"],
    ];
    for args in reads {
        succeeded(&project, LEAD, "json", args)?;
    }
    for args in [&["session", "fading"][..], &["context"], &["memory", "list"], &["inbox"]] {
        succeeded(&project, SAM, "json", args)?;
    }
    for args in [&["session", "fading", "s1"][..], &["context", "--session", "s1"], &["task", "list"], &["inbox"]] {
        succeeded(&project, PERSON, "text", args)?;
    }
    let after = records(&project)?;
    let changed = before.iter().filter(|(id, was)| after.get(*id) != Some(was)).map(|(id, _)| id);
    let made = after.keys().filter(|id| !before.contains_key(*id));
    let differ: Vec<_> = changed.chain(made).collect();
    assert!(differ.is_empty(), "{differ:?} are not as they were");
    Ok(())
}
