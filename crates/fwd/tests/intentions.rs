//! `fwd intention` through the CLI, against a scratch daemon of the test's own that hosts two
//! projects, alpha and beta, made by the person `tester`: an agent records what the person wants,
//! in their words read whole from standard input; an intention of another project is shown with
//! its project; a record of another project that is no intention is refused as that project's;
//! the list holds its project's intentions; an agent assigns itself one and unassigns it, and
//! lists those assigned to any of its principals, past one it cannot read; each change writes a
//! comment saying what it was, with the caller's note; and a client of the daemon reads an
//! intention as one record through each of its views, by a list, by its id, followed and live.

use ankurah::changes::ChangeSet;
use ankurah::signals::{Peek, Subscribe};
use ankurah::EntityId;
use ankurah_commons::property::Timestamp;
use ankurah_commons::records::Closed;
use ankurah_commons::text::QuotationView;
use anyhow::{anyhow, Result};
use fwd_core::daemon::{self, Autostart, Client};
use fwd_core::intentions::IntentionParts;
use fwd_core::model::{PlacementView, RelationKind};
use fwd_core::project::{NamedProject, Paths};
use fwd_core::project_graph::{Followed, Whose};
use serde_json::Value;
use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use tokio::sync::mpsc;

/// The Claude Code session the agent here runs in, whose own thread is the agent.
const SESSION: &str = "0b5e55ed-1d1e-4c0a-9d2e-5ca1ab1e0002";

/// A scratch folder holding a daemon's runtime and data folders and a folder of each project.
struct Scratch {
    dir: tempfile::TempDir,
    alpha: PathBuf,
    beta: PathBuf,
}

impl Scratch {
    fn new() -> Result<Scratch> {
        let dir = tempfile::tempdir()?;
        let (alpha, beta) = (dir.path().join("alpha"), dir.path().join("beta"));
        std::fs::create_dir_all(&alpha)?;
        std::fs::create_dir_all(&beta)?;
        let s = Scratch { dir, alpha, beta };
        s.json(&s.alpha, None, &["init", "--name", "alpha", "--handle", "tester"])?;
        s.json(&s.beta, None, &["init", "--name", "beta", "--handle", "tester"])?;
        Ok(s)
    }

    /// `fwd <args>` in `dir`, reaching this scratch daemon only, as the person, or, stamped as the
    /// fwd plugin stamps a command, as the session's agent `agent`, with `stdin`.
    fn run(&self, dir: &Path, agent: Option<&str>, args: &[&str], stdin: &str) -> Result<Output> {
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
            "FWD_CLAUDE_SESSION",
            "FWD_CLAUDE_AGENT",
            "FWD_CLAUDE_APP_SESSION",
            "CLAUDE_CODE_SESSION_ID",
            "CLAUDE_CODE_HOST_SESSION_ID",
        ] {
            command.env_remove(name);
        }
        if let Some(agent) = agent {
            command.env("FWD_CLAUDE_SESSION", SESSION).env("FWD_CLAUDE_AGENT", agent);
        }
        let mut child =
            command.args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
        child.stdin.take().ok_or_else(|| anyhow!("no stdin"))?.write_all(stdin.as_bytes())?;
        Ok(child.wait_with_output()?)
    }

    /// What `fwd <args>` answers, which must succeed, given `stdin`.
    fn json_in(&self, dir: &Path, agent: Option<&str>, args: &[&str], stdin: &str) -> Result<Value> {
        let out = self.run(dir, agent, &[&["--format", "json"], args].concat(), stdin)?;
        if !out.status.success() {
            return Err(anyhow!("`fwd {}` failed: {}", args.join(" "), String::from_utf8_lossy(&out.stderr)));
        }
        Ok(serde_json::from_slice(&out.stdout)?)
    }

    fn json(&self, dir: &Path, agent: Option<&str>, args: &[&str]) -> Result<Value> {
        self.json_in(dir, agent, args, "")
    }

    /// The id of what `fwd <args>` made.
    fn made(&self, dir: &Path, agent: Option<&str>, args: &[&str], stdin: &str) -> Result<String> {
        let made = self.json_in(dir, agent, args, stdin)?;
        Ok(made["record"]["id"].as_str().ok_or_else(|| anyhow!("no id under record in {made}"))?.to_string())
    }

    /// A client of the project whose folder is `dir`, for what the CLI cannot do: write a value a
    /// later build may store, and read, once or live, through the daemon's socket, as the page
    /// does.
    async fn client(&self, dir: &Path) -> Result<Client> {
        let shown = self.json(dir, None, &["project", "show"])?;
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
        let _ = self.run(self.dir.path(), None, &["daemon", "stop"], "");
    }
}

#[test]
fn an_agent_records_what_the_person_said_and_an_intention_of_another_project_shows_its_project() -> Result<()> {
    let s = Scratch::new()?;
    s.json(&s.alpha, Some("main"), &["principal", "add", "impl-sam", "--role", "implementer"])?;
    let words = "- the list keeps its place\n- and its selection\n";
    let create = ["intention", "create", "Readers keep their place", "--words", "-", "--said-by", "tester"];
    let it = s.made(&s.alpha, Some("main"), &create, words)?;
    let shown = s.json(&s.alpha, None, &["intention", "show", &it])?;
    assert_eq!((shown["words"].as_str(), shown["speaker_handle"].as_str()), (Some(words), Some("tester")));
    assert_eq!(shown["created_by_handle"], "impl-sam");
    let text = String::from_utf8(s.run(&s.alpha, None, &["--format", "text", "intention", "show", &it], "")?.stdout)?;
    let day = fwd_core::decision_log::date(shown["created"].as_i64().ok_or_else(|| anyhow!("no created"))?);
    let short: String = it.chars().take(8).collect();
    let said = "    - the list keeps its place\n    - and its selection";
    let expected =
        format!("{short} Readers keep their place [open]\n  @tester, {day}, written down by @impl-sam:\n{said}\n");
    assert_eq!(text, expected, "built from the intention's views, whose words and who wrote them down");

    let theirs = s.made(&s.beta, None, &["intention", "create", "Builds stay under a minute", "--words", ""], "")?;
    let shown = s.json(&s.alpha, None, &["intention", "show", &theirs])?;
    assert_eq!((&shown["from_project"], &shown["title"]), (&"beta".into(), &"Builds stay under a minute".into()));
    // For people, in its own project: recorded with no words, it ends with who recorded it.
    let out = s.run(&s.beta, None, &["--format", "text", "intention", "show", &theirs], "")?;
    let day = fwd_core::decision_log::date(shown["created"].as_i64().ok_or_else(|| anyhow!("no created"))?);
    let short: String = theirs.chars().take(8).collect();
    let expected = format!("{short} Builds stay under a minute [open]\n  @tester, {day}\n");
    assert_eq!(String::from_utf8(out.stdout)?, expected, "{}", String::from_utf8_lossy(&out.stderr));
    Ok(())
}

/// A whole id that names no intention is taken as it is, in the project the command runs in. That
/// of a quotation of beta's, given in alpha to each command that reads an intention of its
/// project, is refused as a record of beta's, and not as one that does not exist; in beta, whose
/// it is, no intention is found by it.
#[tokio::test]
async fn another_projects_record_that_is_no_intention_is_refused_as_that_projects() -> Result<()> {
    let s = Scratch::new()?;
    let create = ["intention", "create", "Builds stay under a minute", "--words", "a minute, no more"];
    let theirs: EntityId = s.made(&s.beta, None, &create, "")?.parse().map_err(|e| anyhow!("{e:?}"))?;
    let beta = s.client(&s.beta).await?;
    let quotes = beta.graph.relations_to(theirs, Some(RelationKind::RelatesTo)).await?;
    let [quotes] = quotes.as_slice() else { panic!("one quotation, of the words given: {quotes:?}") };
    let (quotation, _): (PlacementView, QuotationView) = beta.graph.get(quotes.from_id()?).await?;
    let id = quotation.id().to_base64();

    let refused = |dir: &Path, args: &[&str]| -> Result<String> {
        let out = s.run(dir, None, args, "")?;
        assert!(!out.status.success(), "`fwd {}` must be refused", args.join(" "));
        Ok(String::from_utf8(out.stderr)?)
    };
    let of_beta = format!(
        "`{id}` moved to project `beta` while this command ran in `alpha`; run the command again, and it runs there"
    );
    for args in [
        &["intention", "show", &id][..],
        &["intention", "reword", &id, "--title", "Builds are quick"],
        &["intention", "fulfil", &id],
        &["intention", "withdraw", &id, "--reason", "not ours"],
    ] {
        let said = refused(&s.alpha, args)?;
        assert!(said.contains(&of_beta), "`fwd {}` said: {said}", args.join(" "));
    }
    let said = refused(&s.beta, &["intention", "show", &id])?;
    assert!(said.contains("not found") && !said.contains("moved to project"), "in beta: {said}");
    Ok(())
}

/// `fwd intention list` lists the intentions of the project it runs in alone, the node holding
/// every project's: alpha's in alpha, beta's in beta.
#[test]
fn the_list_holds_the_intentions_of_the_project_it_runs_in_alone() -> Result<()> {
    let s = Scratch::new()?;
    let create = |dir: &Path, title: &str| s.made(dir, None, &["intention", "create", title, "--words", ""], "");
    let ours = create(&s.alpha, "Readers keep their place")?;
    let theirs = create(&s.beta, "Builds stay under a minute")?;
    let listed = |dir: &Path| -> Result<Vec<Value>> {
        let list = s.json(dir, None, &["intention", "list"])?;
        Ok(list.as_array().into_iter().flatten().map(|r| r["id"].clone()).collect())
    };
    assert_eq!(listed(&s.alpha)?, [Value::from(ours)]);
    assert_eq!(listed(&s.beta)?, [Value::from(theirs)]);
    Ok(())
}

/// `list --active` reads every principal bound to the agent, as `fwd context` does: run in alpha,
/// it lists an intention assigned to the agent's principal of beta alone, and one both its
/// principals hold once.
#[test]
fn the_active_list_covers_every_principal_bound_to_the_agent() -> Result<()> {
    let s = Scratch::new()?;
    for dir in [&s.alpha, &s.beta] {
        s.json(dir, Some("main"), &["principal", "add", "impl-sam", "--role", "implementer"])?;
    }
    let create = |dir: &Path, title: &str| s.made(dir, None, &["intention", "create", title, "--words", ""], "");
    let both = create(&s.alpha, "Readers keep their place")?;
    let betas = create(&s.beta, "Builds stay under a minute")?;
    for dir in [&s.alpha, &s.beta] {
        s.json(dir, Some("main"), &["intention", "assign", &both])?;
    }
    s.json(&s.beta, Some("main"), &["intention", "assign", &betas])?;
    let active = s.json(&s.alpha, Some("main"), &["intention", "list", "--active"])?;
    let ids: Vec<&Value> = active.as_array().into_iter().flatten().map(|r| &r["id"]).collect();
    assert_eq!(ids, [&Value::from(both), &Value::from(betas)], "{active}");
    Ok(())
}

/// An intention assigned to the agent that a later build closed with an outcome this build does not
/// know fails nothing: `list --active` lists the rest, and says on standard error that one could
/// not be read, by its id.
#[tokio::test]
async fn an_intention_whose_status_cannot_be_read_is_counted_and_the_rest_listed() -> Result<()> {
    let s = Scratch::new()?;
    s.json(&s.alpha, Some("main"), &["principal", "add", "impl-sam", "--role", "implementer"])?;
    let create = |title: &str| s.made(&s.alpha, None, &["intention", "create", title, "--words", ""], "");
    let (kept, paused) = (create("Readers keep their place")?, create("Builds stay under a minute")?);
    for id in [&kept, &paused] {
        s.json(&s.alpha, Some("main"), &["intention", "assign", id])?;
    }
    let client = s.client(&s.alpha).await?;
    let id: EntityId = paused.parse().map_err(|e| anyhow!("{e:?}"))?;
    let (placement, _): (PlacementView, IntentionParts) = client.graph.get(id).await?;
    let trx = client.graph.begin();
    let closed =
        Closed { closed: Some(Timestamp::from_unix_millis(1)), by: None, outcome: Some("paused".into()), reason: None };
    trx.edit(&placement)?.add_components(closed).await?;
    trx.commit().await?;
    drop(client);

    let out = s.run(&s.alpha, Some("main"), &["--format", "json", "intention", "list", "--active"], "")?;
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{said}");
    let listed: Value = serde_json::from_slice(&out.stdout)?;
    let ids: Vec<&Value> = listed.as_array().into_iter().flatten().map(|r| &r["id"]).collect();
    assert_eq!(ids, [&Value::from(kept)], "{listed}");
    let counted = format!("1 intentions assigned to you could not be read, the first {}", &paused[..8]);
    assert!(said.contains(&counted), "{said}");
    Ok(())
}

/// A client of the daemon reads through the daemon's socket, as the page's node does. Through one,
/// an intention is one record of several components to each read of the graph: it is listed, read
/// by its id and followed from another project, and the two live reads a page keeps hold it, the
/// project's and the one by ids, each of which hears the rewording another command makes.
#[tokio::test]
async fn a_client_reads_an_intention_through_each_of_its_views_and_hears_it_reworded() -> Result<()> {
    type Whole = (PlacementView, IntentionParts);
    let s = Scratch::new()?;
    let create = ["intention", "create", "Readers keep their place", "--words", "the list stays"];
    let it = s.made(&s.alpha, None, &create, "")?;
    let id: EntityId = it.parse().map_err(|e| anyhow!("{e:?}"))?;
    let (ours, theirs) = (s.client(&s.alpha).await?, s.client(&s.beta).await?);

    let listed: Vec<Whole> = ours.graph.all().await?;
    assert_eq!(listed.iter().map(|(placement, _)| placement.id()).collect::<Vec<_>>(), [id]);
    let (_, (_, title, ..)): Whole = ours.graph.get(id).await?;
    assert_eq!(title.title()?, "Readers keep their place");
    match theirs.graph.follow::<Whole>(id).await? {
        Followed::Held { project: Whose::Other(project), found: (_, (_, title, ..)), .. } => {
            assert_eq!((project.name.as_str(), title.title()?.as_str()), ("alpha", "Readers keep their place"))
        }
        other => panic!("alpha's intention, followed from beta: {other:?}"),
    }

    let project: ankurah::LiveQuery<Whole> = ours.graph.query_all()?.into();
    let named = theirs.graph.follow_live::<Whole>(&BTreeSet::from([id]))?;
    let (tx, mut retitled) = mpsc::unbounded_channel();
    let mut hearing = Vec::new();
    for (read, query) in [("the project's", &project), ("the one by ids", named.live())] {
        query.wait_durable_answered().await?;
        let held: Vec<EntityId> = query.peek().iter().map(|(placement, _)| placement.id()).collect();
        assert_eq!(held, [id], "{read}");
        let tx = tx.clone();
        hearing.push(query.subscribe(move |changes: ChangeSet<Whole>| {
            for (_, (_, title, ..)) in changes.updated() {
                let _ = tx.send((read, title.title()));
            }
        }));
    }

    s.json(&s.alpha, None, &["intention", "reword", &it, "--title", "Readers keep their places"])?;
    // The minute only detects a change that never comes.
    let mut heard = BTreeSet::new();
    while heard.len() < 2 {
        let (read, title) = tokio::time::timeout(std::time::Duration::from_secs(60), retitled.recv())
            .await?
            .ok_or_else(|| anyhow!("the live reads ended"))?;
        if title? == "Readers keep their places" {
            heard.insert(read);
        }
    }
    Ok(())
}

/// impl-sam, an agent of alpha, assigns itself an intention of beta: it is among its active
/// intentions, named with beta, until it is fulfilled, and is unassigned all the same afterwards;
/// assigning it to someone else is refused.
#[test]
fn an_agent_assigns_itself_an_intention_of_another_project_and_unassigns_it_once_it_ended() -> Result<()> {
    let s = Scratch::new()?;
    s.json(&s.alpha, Some("main"), &["principal", "add", "impl-sam", "--role", "implementer"])?;
    let theirs = s.made(&s.beta, None, &["intention", "create", "Builds stay under a minute", "--words", ""], "")?;
    let assigned = s.json(&s.alpha, Some("main"), &["intention", "assign", &theirs])?;
    assert_eq!((&assigned["kind"], &assigned["from"]), (&"assigned_to".into(), &theirs.clone().into()));
    let active = s.json(&s.alpha, Some("main"), &["intention", "list", "--active"])?;
    assert_eq!((&active[0]["id"], &active[0]["project"]), (&theirs.clone().into(), &"beta".into()), "{active}");

    let to_tester = s.run(&s.alpha, Some("main"), &["intention", "assign", &theirs, "--to", "tester"], "")?;
    assert!(!to_tester.status.success() && String::from_utf8_lossy(&to_tester.stderr).contains("leave out --to"));

    s.json(&s.beta, None, &["intention", "fulfil", &theirs])?;
    assert_eq!(s.json(&s.alpha, Some("main"), &["intention", "list", "--active"])?, serde_json::json!([]));
    let unassigned = s.json(&s.alpha, Some("main"), &["intention", "unassign", &theirs])?;
    assert_eq!(unassigned["retracted"], 1);
    Ok(())
}

/// `me` is whoever runs the command: the person in `--said-by`, whose words the intention quotes, and
/// impl-sam in the `--to` that assigns it and in the one that takes it off.
#[test]
fn me_names_whoever_runs_the_command() -> Result<()> {
    let s = Scratch::new()?;
    s.json(&s.alpha, Some("main"), &["principal", "add", "impl-sam", "--role", "implementer"])?;
    let create = ["intention", "create", "Readers keep their place", "--words", "it jumps", "--said-by", "me"];
    let it = s.made(&s.alpha, None, &create, "")?;
    assert_eq!(s.json(&s.alpha, None, &["intention", "show", &it])?["speaker_handle"], "tester");
    s.json(&s.alpha, Some("main"), &["intention", "assign", &it, "--to", "me"])?;
    let off = ["--format", "text", "intention", "unassign", &it, "--to", "me"];
    let said = String::from_utf8(s.run(&s.alpha, Some("main"), &off, "")?.stdout)?;
    assert!(said.ends_with(": no longer assigned to @impl-sam\n"), "{said}");
    Ok(())
}

/// The person takes an intention off the agent's principals of two projects, naming them by their
/// ids, and retitles it, each with `--note`: each change writes a comment on the intention, where
/// it is placed, saying what it was, the note after it, which tells whoever holds it. Taken off one
/// of two principals named, the command and its comment name that one alone.
#[test]
fn each_change_with_a_note_writes_a_comment_saying_what_it_was_and_the_note_after_it() -> Result<()> {
    let s = Scratch::new()?;
    let mut sam = Vec::new();
    for dir in [&s.alpha, &s.beta] {
        let added = s.json(dir, Some("main"), &["principal", "add", "impl-sam", "--role", "implementer"])?;
        sam.push(added["id"].as_str().ok_or_else(|| anyhow!("no id in {added}"))?.to_string());
    }
    let it = s.made(&s.alpha, None, &["intention", "create", "Readers keep their place", "--words", ""], "")?;
    for dir in [&s.alpha, &s.beta] {
        s.json(dir, Some("main"), &["intention", "assign", &it])?;
    }
    let off = ["intention", "unassign", &it, "--to", &sam[0], "--to", &sam[1], "--note", "Not for this session."];
    assert_eq!(s.json(&s.alpha, None, &off)?["retracted"], 2);
    let retitle = ["intention", "reword", &it, "--title", "Readers keep their places", "--note", "Shorter."];
    s.json(&s.alpha, None, &retitle)?;
    // Taken off one of the two it is asked to take it off, it names that one alone.
    s.json(&s.alpha, Some("main"), &["intention", "assign", &it])?;
    let off_one = ["--format", "text", "intention", "unassign", &it, "--to", &sam[0], "--to", &sam[1]];
    let said = String::from_utf8(s.run(&s.alpha, None, &off_one, "")?.stdout)?;
    assert!(said.ends_with(": no longer assigned to @impl-sam\n"), "{said}");

    let messages = s.json(&s.alpha, None, &["message", "list"])?;
    let mut said: Vec<&str> = messages.as_array().into_iter().flatten().filter_map(|m| m["content"].as_str()).collect();
    said.sort();
    assert_eq!(
        said,
        [
            "Retitled from “Readers keep their place” to “Readers keep their places”.\n\nShorter.",
            format!("Taken off [[{}]] and [[{}]].\n\nNot for this session.", sam[0], sam[1]).as_str(),
            format!("Taken off [[{}]].", sam[0]).as_str()
        ]
    );
    Ok(())
}

/// An agent's response to an intention of another project is a comment on it, made where the
/// intention is placed, as the agent's principal of the project the command runs in, in words read
/// whole from standard input; a title, a
/// reason or a note is read from it the same way, one of them alone, since it is read once.
#[test]
fn a_response_is_made_where_the_intention_is_and_a_text_of_an_act_is_read_from_standard_input() -> Result<()> {
    let s = Scratch::new()?;
    s.json(&s.alpha, Some("main"), &["principal", "add", "impl-sam", "--role", "implementer"])?;
    let theirs = s.made(&s.beta, None, &["intention", "create", "Builds stay under a minute", "--words", ""], "")?;
    let text = "- only the release builds\n\nThe debug ones may take longer.\n";
    let responded = s.json_in(&s.alpha, Some("main"), &["intention", "respond", &theirs, "-"], text)?;
    assert_eq!((&responded["record"]["content"], &responded["record"]["project"]), (&text.into(), &"beta".into()));

    let both = s.run(&s.beta, None, &["intention", "reword", &theirs, "--title", "-", "--note", "-"], "Builds")?;
    let said = String::from_utf8_lossy(&both.stderr);
    assert!(!both.status.success() && said.contains("standard input is read once"), "{said}");
    let reason = "- not ours to promise\n";
    let withdrawn = s.json_in(&s.beta, None, &["intention", "withdraw", &theirs, "--reason", "-"], reason)?;
    assert_eq!(withdrawn["closed_reason"], "- not ours to promise");
    Ok(())
}
