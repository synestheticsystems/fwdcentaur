//! `fwd memory` through the CLI, against a scratch daemon of the test's own that hosts two projects,
//! widgets and relay, made by the person `tester`, with the agents of two sessions: what each list
//! holds and says of a memory that is not the reader's, what a list says of those it cannot read, in
//! which order a command takes its ids, and that reading a memory touches nothing.

#[path = "../../fwd-core/tests/common/relation_of_a_word.rs"]
mod relation_of_a_word;

use ankurah::property::Ref;
use ankurah::EntityId;
use ankurah_commons::property::Timestamp;
use ankurah_commons::records::{Closed, Created, Description, Reason, Title};
use anyhow::{anyhow, Result};
use fwd_core::daemon::{self, Autostart, Client};
use fwd_core::memories::PlacedMemory;
use fwd_core::model::{Memory, Placement, PrincipalKind, RelationStatus};
use fwd_core::ops;
use fwd_core::project::{NamedProject, Paths};
use fwd_core::rules::short_id;
use relation_of_a_word::make_relation;
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// The session whose own thread is lead-ines and whose subagent `a1` is impl-sam, and the session
/// whose own thread is impl-tide.
const S1: &str = "0b5e55ed-1d1e-4c0a-9d2e-5ca1ab1e0003";
const S2: &str = "0b5e55ed-1d1e-4c0a-9d2e-5ca1ab1e0004";
const LEAD: Agent = Some((S1, "main"));
const SAM: Agent = Some((S1, "a1"));
const TIDE: Agent = Some((S2, "main"));

const RETRY: &str = "On version 0.24 of its library the websocket client retries reads alone";
const BACKOFF: &str = "The backoff has a cap of thirty seconds";
const WHY: &str = "a write sent again made two records in the reconnect test";
const GUIDANCE: &str = "it holds where it was learned, so check that it fits before you rely on it";
const GUIDANCE_FOR_LIST: &str =
    "A memory that is not attached to you holds where it was learned, so check that it fits before you rely on it.";

/// The session and the agent the fwd plugin stamps a command with; none for a person's.
type Agent = Option<(&'static str, &'static str)>;

/// A scratch folder holding a daemon's runtime and data folders and a folder of each project.
struct Scratch {
    dir: tempfile::TempDir,
    widgets: PathBuf,
    relay: PathBuf,
}

impl Scratch {
    fn new() -> Result<Scratch> {
        let dir = tempfile::tempdir()?;
        let (widgets, relay) = (dir.path().join("widgets"), dir.path().join("relay"));
        std::fs::create_dir_all(&widgets)?;
        std::fs::create_dir_all(&relay)?;
        let s = Scratch { dir, widgets, relay };
        s.json(&s.widgets, None, &["init", "--name", "widgets", "--handle", "tester"])?;
        s.json(&s.relay, None, &["init", "--name", "relay", "--handle", "tester"])?;
        for (agent, name, role) in
            [(LEAD, "lead-ines", "lead"), (SAM, "impl-sam", "implementer"), (TIDE, "impl-tide", "implementer")]
        {
            s.json(&s.widgets, agent, &["principal", "add", name, "--role", role])?;
        }
        Ok(s)
    }

    /// `fwd <args>` in `dir`, reaching this scratch daemon only, with the variables `env` and no other
    /// that says who runs it, given `stdin`.
    fn run_with(&self, dir: &Path, env: &[(&str, &str)], args: &[&str], stdin: &str) -> Result<Output> {
        let mut command = Command::new(env!("CARGO_BIN_EXE_fwd"));
        command
            .current_dir(dir)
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
        let mut child = command
            .envs(env.iter().copied())
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        child.stdin.take().ok_or_else(|| anyhow!("no stdin"))?.write_all(stdin.as_bytes())?;
        Ok(child.wait_with_output()?)
    }

    /// `fwd <args>` in `dir` as `agent`, or as the person.
    fn run(&self, dir: &Path, agent: Agent, args: &[&str]) -> Result<Output> {
        let env: Vec<(&str, &str)> = agent
            .map(|(session, agent)| [("FWD_CLAUDE_SESSION", session), ("FWD_CLAUDE_AGENT", agent)])
            .into_iter()
            .flatten()
            .collect();
        self.run_with(dir, &env, args, "")
    }

    /// What `fwd <args>` answers as JSON, which must succeed.
    fn json(&self, dir: &Path, agent: Agent, args: &[&str]) -> Result<Value> {
        let out = self.run(dir, agent, &[&["--format", "json"], args].concat())?;
        if !out.status.success() {
            return Err(anyhow!("`fwd {}` failed: {}", args.join(" "), String::from_utf8_lossy(&out.stderr)));
        }
        Ok(serde_json::from_slice(&out.stdout)?)
    }

    /// What `fwd <args>` in widgets answers for people, which must succeed.
    fn text(&self, agent: Agent, args: &[&str]) -> Result<String> {
        let out = self.run(&self.widgets, agent, &[&["--format", "text"], args].concat())?;
        if !out.status.success() {
            return Err(anyhow!("`fwd {}` failed: {}", args.join(" "), String::from_utf8_lossy(&out.stderr)));
        }
        Ok(String::from_utf8(out.stdout)?)
    }

    /// What `fwd <args>` in widgets says on standard error, which must fail.
    fn refused(&self, agent: Agent, args: &[&str]) -> Result<String> {
        let out = self.run(&self.widgets, agent, args)?;
        assert!(!out.status.success(), "`fwd {}` ran", args.join(" "));
        Ok(String::from_utf8_lossy(&out.stderr).into_owned())
    }

    /// The id of the memory `agent` writes down in widgets.
    fn memory(&self, agent: Agent, title: &str) -> Result<String> {
        let made = self.json(&self.widgets, agent, &["memory", "create", title, "--why", WHY])?;
        Ok(made["record"]["id"].as_str().ok_or_else(|| anyhow!("no id under record in {made}"))?.to_string())
    }

    /// The ids `fwd memory list` gives `agent` in widgets, with `flags`.
    fn listed(&self, agent: Agent, flags: &[&str]) -> Result<Vec<String>> {
        let list = self.json(&self.widgets, agent, &[&["memory", "list"], flags].concat())?;
        Ok(list.as_array().into_iter().flatten().filter_map(|m| m["id"].as_str()).map(String::from).collect())
    }

    /// Ends the memory `id` as `closed` says, which no command does.
    async fn end(&self, id: &str, closed: Closed) -> Result<()> {
        let client = self.client().await?;
        let (placement, _): PlacedMemory = client.graph.get(entity(id)?).await?;
        let trx = client.graph.begin();
        trx.edit(&placement)?.add_components(closed).await?;
        trx.commit().await?;
        Ok(())
    }

    /// A client of widgets, for what the CLI cannot write: a value a later build may store.
    async fn client(&self) -> Result<Client> {
        let shown = self.json(&self.widgets, None, &["project", "show"])?;
        let project = NamedProject {
            id: shown["id"].as_str().ok_or_else(|| anyhow!("no id in {shown}"))?.parse()?,
            name: shown["name"].as_str().unwrap_or_default().to_string(),
        };
        let paths = Paths { runtime_dir: self.dir.path().join("run"), data_dir: self.dir.path().join("data") };
        daemon::ensure_daemon(&paths, &project, Autostart::Never).await
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = self.run(self.dir.path(), None, &["daemon", "stop"]);
    }
}

/// The id a command printed as `id`.
fn entity(id: &str) -> Result<EntityId> {
    id.parse().map_err(|e| anyhow!("{id} is no id: {e:?}"))
}

/// The end of a memory by a word that this build does not know, as a later one may store it.
fn ended_unknown() -> Closed {
    Closed { closed: Some(Timestamp::from_unix_millis(1)), by: None, outcome: Some("paused".into()), reason: None }
}

/// The first characters of `id`, as fwd prints one.
fn short(id: &str) -> &str {
    &id[..8]
}

/// Waits for the next hour of the clock where this one ends within a minute, so that what a test touches
/// twice it touches in one, and what it wrote down is of the day that [`today`] gives after it.
fn early_in_an_hour() {
    let left = 3_600_000 - fwd_core::now_ms().rem_euclid(3_600_000);
    if left < 60_000 {
        std::thread::sleep(std::time::Duration::from_millis(left as u64));
    }
}

/// Today, as fwd dates what was made now.
fn today() -> String {
    fwd_core::decision_log::date(fwd_core::now_ms())
}

/// The lead's own memory, its subagent's and another session's: the lead lists its own alone, with
/// --session its session's, the last that came first, and with --all every one of the project.
#[test]
fn the_list_holds_the_callers_memories_the_sessions_or_the_projects_as_it_is_asked() -> Result<()> {
    let s = Scratch::new()?;
    let (leads, sams) = (s.memory(LEAD, RETRY)?, s.memory(SAM, BACKOFF)?);
    let tides = s.memory(TIDE, "The relay drops a late ack")?;
    assert_eq!(s.listed(LEAD, &[])?, std::slice::from_ref(&leads));
    assert_eq!(s.listed(LEAD, &["--session"])?, [sams.clone(), leads.clone()]);
    assert_eq!(s.listed(TIDE, &["--session"])?, std::slice::from_ref(&tides));
    assert_eq!(s.listed(LEAD, &["--all"])?, [tides, sams, leads]);
    assert_eq!(s.text(None, &["memory", "list"])?, "no memory attached to you\n");

    // A principal bound to no session has none to list the memories of.
    s.json(&s.widgets, None, &["--as", "impl-reef", "principal", "add", "impl-reef", "--role", "implementer"])?;
    let refused = s.refused(None, &["--as", "impl-reef", "memory", "list", "--session"])?;
    let none = "no session is known for whoever runs this command, so there is none to list the memories of; `fwd memory list` lists those attached to you, and `--all` every one of this project";
    assert!(refused.contains(none), "{refused}");
    Ok(())
}

#[test]
fn the_list_of_a_session_says_to_whom_each_memory_is_attached_with_the_guidance_once() -> Result<()> {
    let s = Scratch::new()?;
    early_in_an_hour();
    let (leads, sams) = (s.memory(LEAD, RETRY)?, s.memory(SAM, BACKOFF)?);
    let sams_too = s.memory(SAM, "The cap is read once, at the start")?;
    let day = today();
    let to_sam = format!("not attached to you: attached to @impl-sam (implementer, widgets) since {day}");
    let expected = [
        GUIDANCE_FOR_LIST.to_string(),
        format!("{} {to_sam}: The cap is read once, at the start", short(&sams_too)),
        format!("{} {to_sam}: {BACKOFF}", short(&sams)),
        format!("{} {RETRY}\n", short(&leads)),
    ];
    assert_eq!(s.text(LEAD, &["memory", "list", "--session"])?, expected.join("\n"));
    assert_eq!(s.text(LEAD, &["memory", "list"])?, expected[3], "one's own alone need no guidance");

    let out = s.run(&s.widgets, LEAD, &["--format", "json", "memory", "list", "--session"])?;
    let said = String::from_utf8_lossy(&out.stderr);
    assert_eq!(said.matches(GUIDANCE_FOR_LIST).count(), 1, "{said}");
    let listed: Value = serde_json::from_slice(&out.stdout)?;
    let yours: Vec<&Value> = listed.as_array().into_iter().flatten().map(|m| &m["attached_to_you"]).collect();
    assert_eq!(yours, [&json!(false), &json!(false), &json!(true)]);
    assert_eq!(listed[0]["attached_to"][0]["handle"], "impl-sam");
    Ok(())
}

/// A command in a session whose agents are bound, which the plugin did not stamp, acts as no one: it
/// is refused its own memories rather than told that it has none, and reads the project's.
#[test]
fn a_list_asked_for_by_a_command_that_acts_as_no_one_is_refused() -> Result<()> {
    let s = Scratch::new()?;
    let leads = s.memory(LEAD, RETRY)?;
    let unstamped = [("CLAUDE_CODE_SESSION_ID", S1)];
    let list = |flags: &[&str]| s.run_with(&s.widgets, &unstamped, &[&["memory", "list"], flags].concat(), "");
    for flags in [&[][..], &["--session"]] {
        let refused = list(flags)?;
        let why = String::from_utf8_lossy(&refused.stderr);
        assert!(!refused.status.success() && why.contains("it carries no agent's stamp"), "{flags:?}: {why}");
    }
    let all = list(&["--all", "--format", "text"])?;
    assert!(all.status.success() && String::from_utf8(all.stdout)?.contains(short(&leads)));
    Ok(())
}

/// A memory a later build ended with a word this build does not know is on no list, and each says so; and
/// so does writing another down, which it does not stop, though it may say the same.
#[tokio::test]
async fn memories_that_could_not_be_read_are_said_where_none_is_listed() -> Result<()> {
    let s = Scratch::new()?;
    let leads = s.memory(LEAD, RETRY)?;
    s.end(&leads, ended_unknown()).await?;

    for (flag, which) in
        [(None, "attached to you"), (Some("--session"), "attached to your session"), (Some("--all"), "of this project")]
    {
        for (format, answer) in [("json", "[]\n".to_string()), ("text", format!("no memory {which} can be read\n"))] {
            let args: Vec<&str> = ["--format", format, "memory", "list"].into_iter().chain(flag).collect();
            let out = s.run(&s.widgets, LEAD, &args)?;
            assert_eq!(String::from_utf8_lossy(&out.stdout), answer);
            let said = String::from_utf8_lossy(&out.stderr);
            let counted = format!("fwd: 1 memory {which} could not be read, {}\n", short(&leads));
            assert!(said.contains(&counted), "{said}");
        }
    }

    let create = ["--format", "json", "memory", "create", RETRY, "--why", WHY];
    let out = s.run(&s.widgets, SAM, &create)?;
    let said = String::from_utf8_lossy(&out.stderr);
    let not_compared = format!(
        "fwd: 1 memory attached to your session could not be read, {}, and was not compared with this one\n",
        short(&leads)
    );
    assert!(out.status.success() && said.contains(&not_compared), "{said}");
    assert_eq!(serde_json::from_slice::<Value>(&out.stdout)?["record"]["title"], RETRY);
    Ok(())
}

/// A memory without its why and one without its title, as another writer may leave them, attached to the
/// lead: the list counts them, and each command that is given the id of one says that it cannot be read,
/// where one that is given an id of nothing says that there is no such memory.
#[tokio::test]
async fn a_memory_that_lacks_a_part_is_refused_as_one_that_cannot_be_read() -> Result<()> {
    let s = Scratch::new()?;
    let client = s.client().await?;
    let shown = s.json(&s.widgets, LEAD, &["whoami"])?;
    let lead = entity(shown["principal"]["id"].as_str().ok_or_else(|| anyhow!("no principal in {shown}"))?)?;
    let placement = || Placement { project: client.graph.project() };
    let description = || Description { description: "thirty seconds".into() };
    let created = || Created { created: Timestamp::from_unix_millis(1), by: Ref::new(lead) };
    let (title, why) = (Title { title: BACKOFF.into() }, Reason { reason: WHY.into() });
    let trx = client.graph.begin();
    let without_why = trx.create(&(placement(), Memory {}, title, description(), created())).await?.0.id();
    let without_title = trx.create(&(placement(), Memory {}, why, description(), created())).await?.0.id();
    trx.commit().await?;
    for id in [without_why, without_title] {
        make_relation(&client.graph, lead, Some("attached_to"), (id, lead), RelationStatus::Accepted).await?;
    }

    let out = s.run(&s.widgets, LEAD, &["memory", "list"])?;
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(said.contains("fwd: 2 memories attached to you could not be read"), "{said}");
    let lacks =
        |id: EntityId| format!("the memory {} cannot be read: it lacks a part that every memory has", short_id(&id));
    let nothing = EntityId::random();
    let none = format!("{} names no memory the node holds", short_id(&nothing));
    for (id, why) in [(without_why, lacks(without_why)), (without_title, lacks(without_title)), (nothing, none)] {
        for command in [&["show"][..], &["attach"], &["touch", "--for", "the cap"], &["detach", "--reason", "merged"]] {
            let refused = s.refused(LEAD, &[&["memory"], command, &[&id.to_base64()]].concat())?;
            assert!(refused.contains(&why), "`fwd memory {}`: {refused}", command[0]);
        }
    }
    Ok(())
}

/// Two memories of the lead's: one ended with a word this build does not know, which every list of the
/// session says could not be read, and one with an attachment to another session that lacks its status.
/// Both are let go together, and the session is told of neither again.
#[tokio::test]
async fn a_memory_that_cannot_be_read_for_its_end_or_for_another_sessions_attachment_is_let_go() -> Result<()> {
    let s = Scratch::new()?;
    let (ended, attached) = (s.memory(LEAD, RETRY)?, s.memory(LEAD, BACKOFF)?);
    s.end(&ended, ended_unknown()).await?;
    let ids = s.json(&s.widgets, None, &["principal", "list"])?;
    let id_of = |name: &str| ids.as_array().into_iter().flatten().find(|p| p["handle"] == name).map(|p| &p["id"]);
    let tide = id_of("impl-tide").and_then(Value::as_str).ok_or_else(|| anyhow!("no impl-tide in {ids}"))?;
    let (it, tide) = (entity(&attached)?, entity(tide)?);
    make_relation(&s.client().await?.graph, tide, Some("attached_to"), (it, tide), None).await?;

    let detached = s.json(&s.widgets, LEAD, &["memory", "detach", "--reason", "merged", &ended, &attached])?;
    for (place, id) in [&ended, &attached].into_iter().enumerate() {
        assert_eq!(detached[place]["id"], json!(id));
        assert_eq!(detached[place]["detached_from"][0]["handle"], "lead-ines");
    }
    for list in [&["--format", "text", "memory", "list"][..], &["--format", "text", "memory", "list", "--session"]] {
        let out = s.run(&s.widgets, LEAD, list)?;
        let said = (String::from_utf8(out.stdout)?, String::from_utf8(out.stderr)?);
        assert!(said.0.starts_with("no memory attached to you") && !said.1.contains("could not be read"), "{said:?}");
    }
    Ok(())
}

#[test]
fn a_flag_given_after_the_first_memory_is_refused_with_the_order_to_give() -> Result<()> {
    let s = Scratch::new()?;
    let leads = s.memory(LEAD, RETRY)?;
    for (words, flag, order) in [
        (["touch", &leads, "--for", "the reconnect"], "--for", "fwd memory touch --for '<what it bore on>' <id>..."),
        (
            ["detach", &leads, "--reason", "merged"],
            "--reason",
            "fwd memory detach --reason '<why>' [--from <principal>]... <id>...",
        ),
        (["detach", &leads, "--from", "lead-ines"], "--from", "fwd memory detach --reason '<why>'"),
    ] {
        let refused = s.refused(LEAD, &[&["memory"], &words[..]].concat())?;
        assert!(refused.contains(&format!("`{flag}` comes before the memories, which come last")), "{refused}");
        assert!(refused.contains(order), "{refused}");
    }
    assert_eq!(s.listed(LEAD, &[])?, [leads]);
    Ok(())
}

/// The project's relations are the same after each way of reading a memory as before, and a touch on
/// purpose is one more, which a second within the hour answers with.
#[test]
fn a_memory_that_was_listed_shown_or_printed_was_not_touched() -> Result<()> {
    let s = Scratch::new()?;
    let leads = s.memory(LEAD, RETRY)?;
    let relations = || s.json(&s.widgets, None, &["relations", &leads]);
    let before = relations()?;
    for read in [
        &["memory", "list"][..],
        &["memory", "list", "--session"],
        &["memory", "list", "--all"],
        &["memory", "show", &leads],
        &["context"],
        &["graph"],
    ] {
        s.json(&s.widgets, LEAD, read)?;
        assert_eq!(relations()?, before, "after `fwd {}`", read.join(" "));
    }

    early_in_an_hour();
    let touch = |occasion: &str| s.json(&s.widgets, LEAD, &["memory", "touch", "--for", occasion, &leads]);
    let touched = touch("the cap on the backoff")?;
    assert_eq!((&touched[0]["written"], &touched[0]["touch"]["for"]), (&json!(true), &json!("the cap on the backoff")));
    let again = touch("the reconnect")?;
    assert_eq!((&again[0]["written"], &again[0]["touch"]), (&json!(false), &touched[0]["touch"]));
    let said = s.text(LEAD, &["memory", "touch", "--for", "the reconnect", &leads])?;
    assert!(said.contains("not touched again") && said.contains("for \"the cap on the backoff\""), "{said}");
    assert_ne!(relations()?, before);
    Ok(())
}

/// Touched for a task and then for the same task within the hour, a memory of the lead's is not touched
/// again: the answer says so and what the touch that stands was for, the task by the start of its id. A
/// memory touched beside it, for the first time, is.
#[test]
fn a_touch_that_is_not_written_says_which_stands_and_what_for() -> Result<()> {
    let s = Scratch::new()?;
    let (leads, sams) = (s.memory(LEAD, RETRY)?, s.memory(SAM, BACKOFF)?);
    let task = s.json(&s.widgets, None, &["task", "create", "Cap the backoff", "--why", "it grows"])?;
    let task = task["record"]["id"].as_str().ok_or_else(|| anyhow!("no id in {task}"))?;
    let words = format!("the cap: [[{task}]]");
    early_in_an_hour();
    let touch = |ids: &[&str]| s.text(LEAD, &[&["memory", "touch", "--for", &words], ids].concat());
    assert_eq!(touch(&[&leads])?, format!("{} touched: {RETRY}\n", short(&leads)));
    let said = touch(&[&leads, &sams])?;
    let [stands, touched] = said.lines().collect::<Vec<_>>()[..] else { panic!("two lines: {said}") };
    // Between the two, how long ago that was.
    let (begins, ends) = (
        format!("{} not touched again: you touched it ", short(&leads)),
        format!(
            " for \"the cap: [{}]\"; one touch is kept for each hour of the clock, and another only for work that none of them names, so this one was not written",
            short(task)
        ),
    );
    assert!(stands.starts_with(&begins) && stands.ends_with(&ends), "{stands}");
    assert_eq!(touched, format!("{} touched: {BACKOFF}", short(&sams)));
    Ok(())
}

/// Another session's memory says on its first line to whom it is attached, once detached to whom it was,
/// by whom and why it was let go, and that it holds where it was learned; the reader's own says neither. Its
/// texts are read from standard input as they are.
#[test]
fn a_memory_that_is_not_the_readers_says_so_before_anything_else() -> Result<()> {
    let s = Scratch::new()?;
    early_in_an_hour();
    let env = [("FWD_CLAUDE_SESSION", S1), ("FWD_CLAUDE_AGENT", "a1")];
    let create = ["--format", "json", "memory", "create", RETRY, "--why", WHY, "--description", "-"];
    let made = s.run_with(&s.widgets, &env, &create, "- reads only\n- never a write\n")?;
    let made: Value = serde_json::from_slice(&made.stdout)?;
    let id = made["record"]["id"].as_str().ok_or_else(|| anyhow!("no id in {made}"))?;
    let day = today();
    let shown = |agent: Agent| s.text(agent, &["memory", "show", id]);
    let body =
        format!("  {RETRY}\n  why: {WHY}\n  - reads only\n  - never a write\n  written down by @impl-sam, {day}\n");
    let theirs = format!("attached to @impl-sam (implementer, widgets) since {day}");
    let start = short(id);
    assert_eq!(shown(TIDE)?, format!("{start} not attached to you: {theirs}; {GUIDANCE}\n{body}"));
    assert_eq!(shown(SAM)?, format!("{start} attached to you since {day}\n{body}"));

    s.text(SAM, &["memory", "touch", "--for", "the reconnect", id])?;
    s.text(LEAD, &["memory", "detach", "--reason", "the retry it was for is merged", id])?;
    let last = format!(
        "attached to no one, last detached from @impl-sam (implementer, widgets) on {day}: \"the retry it was for is merged\""
    );
    let history = format!(
        "  touched once, by @impl-sam on {day}: \"the reconnect\"\n  detached from @impl-sam by @lead-ines on {day}, attached since {day}: \"the retry it was for is merged\"\n"
    );
    assert_eq!(shown(SAM)?, format!("{start} not attached to you: {last}; {GUIDANCE}\n{body}{history}"));
    let all = s.text(TIDE, &["memory", "list", "--all"])?;
    assert_eq!(all, format!("{GUIDANCE_FOR_LIST}\n{start} not attached to you: {last}: {RETRY}\n"));

    let read = s.json(&s.widgets, TIDE, &["memory", "show", id])?;
    assert_eq!((&read["attached_to_you"], &read["guidance"]), (&json!(false), &json!(GUIDANCE)));
    let let_go = &read["detached_from"][0];
    let said = (&let_go["handle"], &let_go["detached_by_handle"], &let_go["reason"]);
    assert_eq!(said, (&json!("impl-sam"), &json!("lead-ines"), &json!("the retry it was for is merged")));
    assert_eq!((&read["touches"]["count"], &read["touches"]["last"][0]["by_handle"]), (&json!(1), &json!("impl-sam")));
    Ok(())
}

/// Whoever names whom to take a memory off by a name that an agent and a person of the project share is
/// told of the two, not that no id starts so, though the name could be the start of one; the id of one
/// names it.
#[tokio::test]
async fn a_memory_is_detached_from_neither_of_two_that_share_the_name_given() -> Result<()> {
    let s = Scratch::new()?;
    let sams = s.memory(SAM, RETRY)?;
    ops::ensure_principal(&s.client().await?.graph, "impl-sam", "", PrincipalKind::Human, None).await?;
    let shown = s.json(&s.widgets, None, &["memory", "show", &sams])?;
    let sam = shown["attached_to"][0]["id"].as_str().ok_or_else(|| anyhow!("no principal in {shown}"))?;

    let refused = s.refused(None, &["memory", "detach", "--reason", "merged", "--from", "impl-sam", &sams])?;
    assert!(refused.contains("2 principals of this project are named `impl-sam`"), "{refused}");
    assert_eq!(s.listed(SAM, &[])?, std::slice::from_ref(&sams));
    let by_id = ["memory", "detach", "--reason", "merged", "--from", short(sam), &sams];
    let detached = s.json(&s.widgets, None, &by_id)?;
    assert_eq!(detached[0]["detached_from"], json!([{"id": sam, "handle": "impl-sam"}]));
    Ok(())
}

/// A memory withdrawn by the lead, attached to impl-sam still, says how it ended, when, by whom and why
/// before where it stands, in `show` and in the project's list, and holds each of those as JSON.
#[tokio::test]
async fn a_memory_that_has_ended_says_how_before_where_it_stands() -> Result<()> {
    let s = Scratch::new()?;
    early_in_an_hour();
    let sams = s.memory(SAM, RETRY)?;
    let shown = s.json(&s.widgets, LEAD, &["whoami"])?;
    let lead = shown["principal"]["id"].as_str().ok_or_else(|| anyhow!("no principal in {shown}"))?;
    let (at, why) = (1_796_126_400_000, "version 0.25 retries nothing");
    let closed = Closed {
        closed: Some(Timestamp::from_unix_millis(at)),
        by: Some(Ref::new(entity(lead)?)),
        outcome: Some("withdrawn".into()),
        reason: Some(why.into()),
    };
    s.end(&sams, closed).await?;

    let ended = format!("{} withdrawn on {} by @lead-ines: \"{why}\"", short(&sams), fwd_core::decision_log::date(at));
    let to_sam = format!("not attached to you: attached to @impl-sam (implementer, widgets) since {}", today());
    let shown = s.text(LEAD, &["memory", "show", &sams])?;
    assert_eq!(shown.lines().next(), Some(format!("{ended}; {to_sam}; {GUIDANCE}").as_str()));
    let all = s.text(LEAD, &["memory", "list", "--all"])?;
    assert_eq!(all, format!("{GUIDANCE_FOR_LIST}\n{ended}; {to_sam}: {RETRY}\n"));
    let to_you = s.text(SAM, &["memory", "show", &sams])?;
    assert_eq!(to_you.lines().next(), Some(format!("{ended}; attached to you since {}", today()).as_str()));

    let shown = s.json(&s.widgets, LEAD, &["memory", "show", &sams])?;
    let kept = ["status", "closed", "closed_by", "closed_by_handle", "closed_reason"].map(|key| &shown[key]);
    assert_eq!(kept, [&json!("withdrawn"), &json!(at), &json!(lead), &json!("lead-ines"), &json!(why)]);
    Ok(())
}

/// Taken off its writer first and then off another session: the one it was taken off last comes first, for
/// people and as JSON.
#[test]
fn the_attachment_that_ended_last_comes_first_in_text_and_in_json() -> Result<()> {
    let s = Scratch::new()?;
    let sams = s.memory(SAM, RETRY)?;
    s.json(&s.widgets, TIDE, &["memory", "attach", &sams])?;
    for agent in [SAM, TIDE] {
        s.json(&s.widgets, agent, &["memory", "detach", "--reason", "merged", &sams])?;
    }
    let shown = s.text(LEAD, &["memory", "show", &sams])?;
    let by: Vec<&str> =
        shown.lines().filter_map(|line| line.strip_prefix("  detached by @")?.split(' ').next()).collect();
    assert_eq!(by, ["impl-tide", "impl-sam"], "{shown}");
    let shown = s.json(&s.widgets, LEAD, &["memory", "show", &sams])?;
    let from: Vec<&Value> = shown["detached_from"].as_array().into_iter().flatten().map(|a| &a["handle"]).collect();
    assert_eq!(from, ["impl-tide", "impl-sam"], "{shown}");
    Ok(())
}

/// From relay, the first characters of a memory of widgets show it there, and attach it and detach it
/// for the agent of relay.
#[test]
fn a_start_of_a_memorys_id_names_it_from_another_project() -> Result<()> {
    let s = Scratch::new()?;
    s.json(&s.relay, TIDE, &["principal", "add", "impl-tide", "--role", "implementer"])?;
    let leads = s.memory(LEAD, RETRY)?;
    let shown = s.json(&s.relay, TIDE, &["memory", "show", short(&leads)])?;
    assert_eq!((&shown["id"], &shown["from_project"]), (&json!(leads), &json!("widgets")));
    s.json(&s.relay, TIDE, &["memory", "attach", short(&leads)])?;
    let listed = s.json(&s.relay, TIDE, &["memory", "list"])?;
    assert_eq!((&listed[0]["id"], &listed[0]["project"]), (&json!(leads), &json!("widgets")));
    let detached = s.json(&s.relay, TIDE, &["memory", "detach", "--reason", "read", short(&leads)])?;
    assert_eq!(detached[0]["detached_from"][0]["handle"], "impl-tide");
    assert_eq!(s.json(&s.relay, TIDE, &["memory", "list"])?, json!([]));
    Ok(())
}
