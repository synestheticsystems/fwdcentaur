//! A Claude Code session the desktop app hosts keeps its agents' principals across its
//! conversations (docs/DECISIONS.md, D276, D277 and D278; `fwd_core::session_key`): the CLI reads
//! the app's id for the session beside the conversation's id, from the plugin's stamp, from a
//! hook's environment or from an unstamped command's, and keys the session by it where the app's
//! own record of the session lists the conversation, which these tests write where the app keeps
//! it, under a scratch home folder. Each test runs the CLI against a scratch daemon of its own,
//! which hosts two projects, alpha and beta, that the person `tester` made.

#[path = "common/environment.rs"]
mod environment;

use anyhow::{anyhow, Result};
use fwd_core::anchoring::git;
use fwd_core::daemon::{self, Autostart, Client};
use fwd_core::model::AgentRole;
use fwd_core::ops;
use fwd_core::project::{NamedProject, Paths};
use fwd_core::rules;
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The app's id for the session.
const X: &str = "local_0a0a0a0a-0a0a-4a0a-8a0a-0a0a0a0a0a0a";
/// The session's first conversation, the one a rewind started, and the one a `/clear` started.
const C1: &str = "11111111-1111-4111-8111-111111111111";
const C2: &str = "22222222-2222-4222-8222-222222222222";
const C3: &str = "33333333-3333-4333-8333-333333333333";
/// The conversation of an engine an agent started from inside the session, which inherits its app
/// id and which the app's record does not list.
const NESTED: &str = "99999999-9999-4999-8999-999999999999";

/// A scratch folder holding a daemon's runtime and data folders, a checkout of each of its two
/// projects, and the home folder the CLI reads the app's records under. The daemon is stopped when
/// the test ends.
struct Scratch {
    dir: tempfile::TempDir,
    alpha: PathBuf,
}

impl Scratch {
    fn new() -> Result<Scratch> {
        let dir = tempfile::tempdir()?;
        let checkout = |name: &str| -> Result<PathBuf> {
            let root = dir.path().join(name);
            std::fs::create_dir_all(&root)?;
            git(&root, &["init", "-q", "-b", "main"])?;
            git(&root, &["remote", "add", "origin", &format!("git@example.com:t/{name}.git")])?;
            Ok(root)
        };
        let (alpha, beta) = (checkout("alpha")?, checkout("beta")?);
        let s = Scratch { dir, alpha };
        s.json(&s.alpha, &[], &["init", "--name", "alpha", "--handle", "tester"])?;
        s.json(&beta, &[], &["init", "--name", "beta", "--handle", "tester"])?;
        Ok(s)
    }

    /// Writes the app's record of the session `X` as the app keeps it: its current conversation
    /// `current` and, only where it has had any, as the app leaves the key out otherwise, its earlier
    /// ones `prior`, the earliest first, with a field fwd does not read.
    fn app_lists(&self, current: &str, prior: &[&str]) -> Result<()> {
        let folder = self.dir.path().join("home/Library/Application Support/Claude/claude-code-sessions/account/org");
        std::fs::create_dir_all(&folder)?;
        let mut record = json!({"sessionId": X, "cliSessionId": current, "lastActivityAt": 1_796_690_607_163_i64, "title": "a session"});
        if !prior.is_empty() {
            record["priorCliSessionIds"] = json!(prior);
        }
        Ok(std::fs::write(folder.join(format!("{X}.json")), record.to_string())?)
    }

    /// `fwd <args>` in `dir`, reaching this scratch daemon only, its home folder this scratch's,
    /// with none of the caller's settings that would choose another project, principal, agent or
    /// session, and `env` besides.
    fn command(&self, dir: &Path, env: &[(&str, &str)], args: &[&str]) -> Command {
        self.program(env!("CARGO_BIN_EXE_fwd"), dir, env, args)
    }

    /// `line`, a command line as an agent types it, which names fwd by its bare word, run in `dir`
    /// as [`Scratch::command`] runs fwd, with this build's fwd first on the PATH: what Claude Code
    /// runs where the plugin's hook left the command alone.
    fn typed(&self, dir: &Path, env: &[(&str, &str)], line: &str) -> Result<Command> {
        let mut words = line.split_whitespace();
        let program = words.next().ok_or_else(|| anyhow!("no command in `{line}`"))?;
        let fwd = Path::new(env!("CARGO_BIN_EXE_fwd")).parent().ok_or_else(|| anyhow!("fwd is in no folder"))?;
        let mut command = self.program(program, dir, env, &words.collect::<Vec<_>>());
        command.env("PATH", format!("{}:/usr/bin:/bin", fwd.display()));
        Ok(command)
    }

    /// `program <args>` in `dir`, as [`Scratch::command`] runs fwd.
    fn program(&self, program: &str, dir: &Path, env: &[(&str, &str)], args: &[&str]) -> Command {
        let mut command = Command::new(program);
        command
            .current_dir(dir)
            .env("HOME", self.dir.path().join("home"))
            .env("FWD_RUNTIME_DIR", self.dir.path().join("run"))
            .env("FWD_DATA_DIR", self.dir.path().join("data"))
            .env("FWD_DEV_RUNNER_DIR", self.dir.path().join("dev-runner"));
        for name in environment::OF_THE_CALLER {
            command.env_remove(name);
        }
        command.envs(env.iter().copied()).args(args);
        command
    }

    /// What `fwd <args>` prints, which must succeed.
    fn text(&self, dir: &Path, env: &[(&str, &str)], args: &[&str]) -> Result<String> {
        let out = self.command(dir, env, args).output()?;
        if !out.status.success() {
            return Err(anyhow!("fwd {} failed: {}", args.join(" "), String::from_utf8_lossy(&out.stderr)));
        }
        Ok(String::from_utf8(out.stdout)?)
    }

    /// The JSON `fwd --format json <args>` prints, which must succeed.
    fn json(&self, dir: &Path, env: &[(&str, &str)], args: &[&str]) -> Result<Value> {
        Ok(serde_json::from_str(&self.text(dir, env, &[&["--format", "json"][..], args].concat())?)?)
    }

    /// The JSON `fwd --format json <args>` prints, which must succeed, and what it says on standard
    /// error beside it.
    fn json_saying(&self, dir: &Path, env: &[(&str, &str)], args: &[&str]) -> Result<(Value, String)> {
        let out = self.command(dir, env, &[&["--format", "json"][..], args].concat()).output()?;
        if !out.status.success() {
            return Err(anyhow!("fwd {} failed: {}", args.join(" "), String::from_utf8_lossy(&out.stderr)));
        }
        Ok((serde_json::from_slice(&out.stdout)?, String::from_utf8(out.stderr)?))
    }

    /// The standard error of `fwd <args>`, which must fail.
    fn refusal(&self, dir: &Path, env: &[(&str, &str)], args: &[&str]) -> Result<String> {
        let out = self.command(dir, env, args).output()?;
        if out.status.success() {
            return Err(anyhow!("fwd {} succeeded: {}", args.join(" "), String::from_utf8_lossy(&out.stdout)));
        }
        Ok(String::from_utf8(out.stderr)?)
    }

    /// What `fwd <args>` prints, run as Claude Code runs a hook: `input`, the hook's JSON, on its
    /// standard input, with the ids Claude Code sets in every process of the session.
    fn hook(&self, input: &Value, args: &[&str]) -> Result<String> {
        self.hook_with(input, &[], args)
    }

    /// What `fwd <args>` prints, run as a hook as [`Scratch::hook`] runs it, with `env` besides, as
    /// a settings file's `env` block gives it.
    fn hook_with(&self, input: &Value, env: &[(&str, &str)], args: &[&str]) -> Result<String> {
        let conversation = input["session_id"].as_str().ok_or_else(|| anyhow!("no session_id in {input}"))?;
        let ids = [("CLAUDE_CODE_SESSION_ID", conversation), ("CLAUDE_CODE_HOST_SESSION_ID", X)];
        let mut child = self
            .command(&self.alpha, &[&ids[..], env].concat(), args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        child.stdin.take().ok_or_else(|| anyhow!("no stdin"))?.write_all(input.to_string().as_bytes())?;
        let out = child.wait_with_output()?;
        if !out.status.success() {
            return Err(anyhow!("fwd {} failed: {}", args.join(" "), String::from_utf8_lossy(&out.stderr)));
        }
        Ok(String::from_utf8(out.stdout)?)
    }

    /// A client of alpha, holding its graph, for what the CLI of this build cannot make: a principal
    /// bound under a conversation recorded for a session, as an older build binds one.
    async fn client(&self) -> Result<Client> {
        let shown = self.json(&self.alpha, &[], &["project", "show"])?;
        let project = NamedProject {
            id: shown["id"].as_str().ok_or_else(|| anyhow!("no id in {shown}"))?.parse()?,
            name: shown["name"].as_str().unwrap_or_default().to_string(),
        };
        let paths = Paths { runtime_dir: self.dir.path().join("run"), data_dir: self.dir.path().join("data") };
        daemon::ensure_daemon(&paths, &project, Autostart::Never).await
    }

    /// The principal whose name is `handle` in alpha, as `fwd principal list` gives it.
    fn principal(&self, handle: &str) -> Result<Value> {
        let all = self.json(&self.alpha, &[], &["principal", "list", "--all"])?;
        let found = all.as_array().and_then(|all| all.iter().find(|p| p["handle"] == handle)).cloned();
        found.ok_or_else(|| anyhow!("no principal {handle} in {all}"))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = self.command(self.dir.path(), &[], &["daemon", "stop"]).output();
    }
}

/// The environment of a command the plugin stamped in the conversation `conversation`, run by the
/// agent `agent`, in the session the app's id `X` names.
fn stamped<'a>(conversation: &'a str, agent: &'a str) -> [(&'static str, &'a str); 3] {
    [("FWD_CLAUDE_SESSION", conversation), ("FWD_CLAUDE_AGENT", agent), ("FWD_CLAUDE_APP_SESSION", X)]
}

/// The rewind: the lead and a subagent named in the session's first and only conversation, whose
/// record in the app lists no earlier one, act as themselves in the next, and
/// `fwd context --session` and the session view print the same whichever of the session's
/// conversations or its key they are given, as a skill or a pane names the session.
#[test]
fn a_session_keeps_its_principals_across_a_rewind_and_reads_the_same_by_any_of_its_ids() -> Result<()> {
    let s = Scratch::new()?;
    s.app_lists(C1, &[])?;
    s.json(&s.alpha, &stamped(C1, "main"), &["principal", "add", "lead-sam", "--role", "lead"])?;
    s.json(&s.alpha, &stamped(C1, "a7b8a42"), &["principal", "add", "impl-ana", "--role", "implementer"])?;
    s.app_lists(C2, &[C1])?;
    let lead = s.json(&s.alpha, &stamped(C2, "main"), &["whoami"])?;
    assert_eq!(lead["principal"]["handle"], "lead-sam", "{lead}");
    assert_eq!(lead["subject"], format!("claude-code:{X}/main"));
    let sub = s.json(&s.alpha, &stamped(C2, "a7b8a42"), &["whoami"])?;
    assert_eq!(sub["principal"]["handle"], "impl-ana", "{sub}");
    let task = s.json(&s.alpha, &stamped(C2, "main"), &["task", "create", "Keep the session"])?;
    let task = task["record"]["id"].as_str().ok_or_else(|| anyhow!("no task id"))?.to_string();
    s.json(&s.alpha, &stamped(C2, "main"), &["task", "start", &task])?;

    let printed: Vec<String> = [C1, C2, X]
        .iter()
        .map(|named| s.text(&s.alpha, &[], &["context", "--session", named, "--format", "text"]))
        .collect::<Result<_>>()?;
    assert!(printed[0].contains("lead-sam") && printed[0].contains("Keep the session"), "{}", printed[0]);
    assert_eq!(printed[1], printed[0], "by the later conversation");
    assert_eq!(printed[2], printed[0], "by the key");
    let views: Vec<String> = [C1, C2, X]
        .iter()
        .map(|named| s.text(s.dir.path(), &[], &["session", "view", named]))
        .collect::<Result<_>>()?;
    let view: Value = serde_json::from_str(&views[0])?;
    assert_eq!(view["lines"], json!([]), "the session has a principal: {view}");
    let active = view["sections"].as_array().into_iter().flatten().find(|s| s["section"] == "active_tasks");
    assert_eq!(active.map(|s| &s["records"][0]["title"]), Some(&json!("Keep the session")), "{view}");
    assert!(view["companion"].as_str().is_some_and(|address| address.ends_with(X)), "{view}");
    assert_eq!(views[1], views[0], "by the later conversation");
    assert_eq!(views[2], views[0], "by the key");
    Ok(())
}

/// After a `/clear`, the session's start hook names a conversation no command has carried yet, and
/// reads for the session's principal, the app's record vouching for it; a conversation the record
/// does not list is keyed by its own id, and the hook reads for no one.
#[test]
fn the_start_hook_of_a_new_conversation_reads_for_the_sessions_principal() -> Result<()> {
    let s = Scratch::new()?;
    s.app_lists(C1, &[])?;
    s.json(&s.alpha, &stamped(C1, "main"), &["principal", "add", "lead-sam", "--role", "lead"])?;
    s.app_lists(C3, &[C1])?;
    let start =
        |conversation: &str| json!({"session_id": conversation, "hook_event_name": "SessionStart", "source": "clear"});
    let listed = s.hook(&start(C3), &["context", "--format", "hook", "--timeout", "10"])?;
    assert!(listed.contains("lead-sam"), "{listed}");
    let unlisted = s.hook(&start(NESTED), &["context", "--format", "hook", "--timeout", "10"])?;
    assert!(unlisted.contains(&format!("claude-code:{NESTED}/main")) && !unlisted.contains("lead-sam"), "{unlisted}");
    Ok(())
}

/// A command the plugin did not stamp, in a later conversation of a session whose agents are bound,
/// is refused its writes, as in the conversation they were named in, naming the session by its key;
/// a `--as` typed on it writes, as before.
#[test]
fn an_unstamped_write_in_a_later_conversation_of_a_bound_session_is_refused() -> Result<()> {
    let s = Scratch::new()?;
    s.app_lists(C1, &[])?;
    s.json(&s.alpha, &stamped(C1, "main"), &["principal", "add", "lead-sam", "--role", "lead"])?;
    s.app_lists(C2, &[C1])?;
    let unstamped = [("CLAUDE_CODE_SESSION_ID", C2), ("CLAUDE_CODE_HOST_SESSION_ID", X)];
    let refused = s.refusal(&s.alpha, &unstamped, &["task", "create", "Unstamped"])?;
    let expected =
        format!("this command runs in the Claude Code session {X}, whose agents act as themselves (@lead-sam");
    assert!(refused.contains(&expected), "{refused}");
    s.json(&s.alpha, &unstamped, &["--as", "tester", "task", "create", "Typed in the session"])?;
    Ok(())
}

/// A principal an agent named before fwd read the app's id is bound under its conversation's id; the
/// first command that carries that conversation with the key, the app vouching, moves it to the
/// key, and the agent acts as it from then on, in that conversation and the next.
#[test]
fn a_principal_bound_under_its_conversations_id_moves_to_the_key() -> Result<()> {
    let s = Scratch::new()?;
    let before = [("FWD_CLAUDE_SESSION", C1), ("FWD_CLAUDE_AGENT", "main")];
    s.json(&s.alpha, &before, &["principal", "add", "lead-old", "--role", "lead"])?;
    assert_eq!(s.principal("lead-old")?["subject"], format!("claude-code:{C1}/main"));
    s.app_lists(C1, &[])?;
    let now = s.json(&s.alpha, &stamped(C1, "main"), &["whoami"])?;
    assert_eq!(now["principal"]["handle"], "lead-old", "{now}");
    assert_eq!(s.principal("lead-old")?["subject"], format!("claude-code:{X}/main"));
    s.app_lists(C2, &[C1])?;
    assert_eq!(s.json(&s.alpha, &stamped(C2, "main"), &["whoami"])?["principal"]["handle"], "lead-old");
    Ok(())
}

/// A subagent named itself before fwd read the app's id, and retired itself when its job ended, as
/// the skills tell it to; the session's lead is bound beside it. Resumed after a rewind, as the
/// skills tell every resumed subagent, it is named by `fwd whoami` as its retired principal, is
/// refused a write with the way back, and comes back with `fwd principal add <its name> --role
/// <role>`, bound under the key from then on; the lead is the lead throughout.
#[test]
fn a_resumed_subagents_retired_principal_is_named_refused_and_comes_back_under_the_key() -> Result<()> {
    let s = Scratch::new()?;
    let before = |agent| [("FWD_CLAUDE_SESSION", C1), ("FWD_CLAUDE_AGENT", agent)];
    s.json(&s.alpha, &before("main"), &["principal", "add", "lead-old", "--role", "lead"])?;
    s.json(&s.alpha, &before("a1"), &["principal", "add", "impl-done", "--role", "implementer"])?;
    s.json(&s.alpha, &before("a1"), &["principal", "retire", "impl-done"])?;
    s.app_lists(C2, &[C1])?;
    let lead = s.json(&s.alpha, &stamped(C2, "main"), &["whoami"])?;
    assert_eq!(lead["principal"]["handle"], "lead-old", "{lead}");

    let named = s.json(&s.alpha, &stamped(C2, "a1"), &["whoami"])?;
    assert_eq!(named["principal"]["handle"], "impl-done", "{named}");
    assert_eq!(named["principal"]["active"], false, "{named}");
    assert_eq!(named["session"]["keyed_by"], "app", "{named}");
    let refused = s.refusal(&s.alpha, &stamped(C2, "a1"), &["task", "create", "More work"])?;
    let way_back = "`@impl-done` is retired, and a retired principal writes nothing, since no picker offers it: to write again, bring it back first with `fwd principal add impl-done --role implementer`, run as it";
    assert!(refused.contains(way_back), "{refused}");
    s.json(&s.alpha, &stamped(C2, "a1"), &["principal", "add", "impl-done", "--role", "implementer"])?;
    let back = s.json(&s.alpha, &stamped(C2, "a1"), &["whoami"])?;
    assert_eq!((&back["principal"]["handle"], &back["principal"]["active"]), (&json!("impl-done"), &json!(true)));
    assert_eq!(back["session"]["keyed_by"], "app", "{back}");
    assert_eq!(s.principal("impl-done")?["subject"], format!("claude-code:{X}/a1"));
    let lead = s.json(&s.alpha, &stamped(C2, "main"), &["whoami"])?;
    assert_eq!(lead["principal"]["handle"], "lead-old", "{lead}");
    Ok(())
}

/// An engine an agent starts from inside the session inherits its app id, with a conversation of
/// its own the app's record does not list: it is not the session, and is keyed by its own
/// conversation, as an unknown conversation named to `fwd context --session` is.
#[test]
fn an_engine_started_from_inside_the_session_is_not_the_session() -> Result<()> {
    let s = Scratch::new()?;
    s.app_lists(C1, &[])?;
    s.json(&s.alpha, &stamped(C1, "main"), &["principal", "add", "lead-sam", "--role", "lead"])?;
    let nested = s.json(&s.alpha, &stamped(NESTED, "main"), &["whoami"])?;
    assert_eq!(nested["principal"], Value::Null, "{nested}");
    assert_eq!(nested["subject"], format!("claude-code:{NESTED}/main"));
    let printed = s.text(&s.alpha, &[], &["context", "--session", NESTED, "--format", "text"])?;
    assert!(
        printed.contains(&format!("the own thread of the session {NESTED} in any")) && !printed.contains("lead-sam"),
        "{printed}"
    );
    Ok(())
}

/// An agent no principal is bound to is told how it comes to hold work by what fwd knows of its
/// session: in a session the app keys, to name itself and never to succeed another; inside a
/// desktop session fwd knows, whose record does not list the conversation yet, to run the command
/// again shortly, in text and in JSON; keyed by its own conversation, as in a terminal, either.
#[test]
fn an_unbound_agent_is_told_what_fwd_knows_of_its_session() -> Result<()> {
    let s = Scratch::new()?;
    s.app_lists(C1, &[])?;
    let kept = s.text(&s.alpha, &stamped(C1, "main"), &["context", "--format", "text"])?;
    assert!(kept.contains(&format!("claude-code:{X}/main")) && kept.contains("name yourself"), "{kept}");
    assert!(!kept.contains("--succeeds"), "{kept}");
    let awaiting = s.text(&s.alpha, &stamped(C2, "main"), &["context", "--format", "text"])?;
    let notice = format!("this conversation runs inside the desktop session {X}, whose agents fwd knows, but the desktop app's record of that session does not list this conversation");
    assert!(awaiting.contains(&notice) && !awaiting.contains("--succeeds"), "{awaiting}");
    let fix = s.json(&s.alpha, &stamped(C2, "main"), &["context"])?["fix"].as_str().unwrap_or_default().to_string();
    assert!(fix.starts_with(&format!("this conversation runs inside the desktop session {X}")), "{fix}");
    let terminal = [("FWD_CLAUDE_SESSION", NESTED), ("FWD_CLAUDE_AGENT", "main")];
    let own = s.text(&s.alpha, &terminal, &["context", "--format", "text"])?;
    assert!(own.contains(&format!("claude-code:{NESTED}/main")) && own.contains("--succeeds"), "{own}");
    Ok(())
}

/// An agent whose principal retired in beta is told in alpha, where it has none, how it comes to hold work
/// there by what fwd knows of its session, and then of beta's: in a session the app keys to name itself, and
/// where the app's record does not list its conversation yet to wait.
#[test]
fn an_agent_retired_in_another_project_is_told_what_fwd_knows_of_its_session() -> Result<()> {
    let s = Scratch::new()?;
    let beta = s.alpha.with_file_name("beta");
    s.app_lists(C1, &[])?;
    let itself = "in any project; name yourself with `fwd principal add <name> --role <role>`; @impl-kept in beta";
    let waits =
        format!("in any project; this conversation runs inside the desktop session {X}, whose agents fwd knows");
    for (conversation, name, first) in [(C1, "impl-kept", itself), (C2, "impl-new", waits.as_str())] {
        let env = stamped(conversation, "main");
        s.json(&beta, &env, &["principal", "add", name, "--role", "implementer"])?;
        s.json(&beta, &env, &["principal", "retire", name])?;
        let said = s.text(&s.alpha, &env, &["context", "--format", "text"])?;
        let back = format!("; @{name} in beta is retired, and comes back with `fwd --project 'beta' principal add {name} --role implementer`, run as it\n");
        assert!(said.contains(first) && said.ends_with(&back), "{said}");
    }
    Ok(())
}

/// `fwd context --session` says the same of a session no principal is bound to whether it is named
/// by its key or by one of its conversations, alone or with its issuer, and names it by its key.
#[test]
fn an_unbound_session_reads_the_same_by_its_key_and_by_its_conversation() -> Result<()> {
    let s = Scratch::new()?;
    s.app_lists(C1, &[])?;
    s.json(&s.alpha, &stamped(C1, "main"), &["whoami"])?;
    for issuer in ["", "claude-code:"] {
        let [by_key, by_conversation] = [X, C1].map(|id| format!("{issuer}{id}"));
        let read = |name: &str, format| s.text(&s.alpha, &[], &["context", "--session", name, "--format", format]);
        for format in ["text", "json"] {
            assert_eq!(read(&by_key, format)?, read(&by_conversation, format)?, "{by_conversation} as {format}");
        }
        let text = read(&by_conversation, "text")?;
        assert!(text.contains(&format!("the own thread of the session {by_key} in any project")), "{text}");
    }
    Ok(())
}

/// The window after a rewind before the app writes the new conversation down: the agent, told to
/// wait, named itself anyway beside the session's lead. Once the app lists the conversation, the
/// command that records it says that the new principal stays where it is, naming both, and that the
/// agent acts as the lead.
#[test]
fn a_principal_left_beside_the_sessions_own_is_named_when_its_conversation_is_recorded() -> Result<()> {
    let s = Scratch::new()?;
    s.app_lists(C1, &[])?;
    s.json(&s.alpha, &stamped(C1, "main"), &["principal", "add", "lead-sam", "--role", "lead"])?;
    s.json(&s.alpha, &stamped(C2, "main"), &["principal", "add", "impl-early", "--role", "implementer"])?;
    s.app_lists(C2, &[C1])?;
    let (now, said) = s.json_saying(&s.alpha, &stamped(C2, "main"), &["whoami"])?;
    assert_eq!(now["principal"]["handle"], "lead-sam", "{now}");
    let expected = format!("fwd: in project alpha, @impl-early stays bound to claude-code:{C2}/main, since @lead-sam is bound to the same agent under its session's key and is not retired: the agent acts as @lead-sam\n");
    assert!(said.contains(&expected), "{said}");
    Ok(())
}

/// A thread that named itself before fwd read the app's id, was rewound, and named itself anew
/// without succeeding the first. The first command that keys the session moves the later principal
/// to the key and says that the earlier one stays, the thread acting as the later. The thread
/// retires the later one. Its next command moves the earlier principal to the key and says so on
/// standard error, naming it and the conversation it was bound under, and the thread acts as it;
/// the command after that moves nothing, and says nothing of it.
#[test]
fn a_principal_left_behind_is_its_agents_once_the_other_is_retired_and_the_command_says_so() -> Result<()> {
    let s = Scratch::new()?;
    let before = |conversation| [("FWD_CLAUDE_SESSION", conversation), ("FWD_CLAUDE_AGENT", "main")];
    s.json(&s.alpha, &before(C1), &["principal", "add", "impl-old", "--role", "implementer"])?;
    s.json(&s.alpha, &before(C2), &["principal", "add", "lead-sam", "--role", "lead"])?;
    s.app_lists(C2, &[C1])?;
    let (first, said) = s.json_saying(&s.alpha, &stamped(C2, "main"), &["whoami"])?;
    assert_eq!(first["principal"]["handle"], "lead-sam", "{first}");
    assert!(said.contains("@impl-old stays bound to") && said.contains("the agent acts as @lead-sam\n"), "{said}");

    s.json(&s.alpha, &stamped(C2, "main"), &["principal", "retire", "lead-sam"])?;
    let (now, said) = s.json_saying(&s.alpha, &stamped(C2, "main"), &["whoami"])?;
    let expected = format!("fwd: in project alpha, @impl-old was bound under the conversation {C1} of its session, and is bound to claude-code:{X}/main now, the same agent under the session's key, where no principal that is not retired was bound: the agent acts as @impl-old now\n");
    assert!(said.contains(&expected), "{said}");
    assert_eq!(now["principal"]["handle"], "impl-old", "{now}");
    let (again, said) = s.json_saying(&s.alpha, &stamped(C2, "main"), &["whoami"])?;
    assert_eq!(again["principal"]["handle"], "impl-old", "{again}");
    assert!(!said.contains("was bound under the conversation"), "{said}");
    Ok(())
}

/// `fwd whoami` says what the session is keyed by, and where the command carried the app's id and
/// it is not the key, why: the app's record does not list the conversation, or none could be read.
#[test]
fn whoami_says_what_the_session_is_keyed_by_and_why() -> Result<()> {
    let s = Scratch::new()?;
    let unread = s.json(&s.alpha, &stamped(C1, "main"), &["whoami"])?;
    let why = format!("the desktop app's record of the session {X} could not be read");
    assert_eq!(unread["session"], json!({"key": C1, "keyed_by": "conversation", "app_session": X, "why": why}));
    s.app_lists(C1, &[])?;
    let keyed = s.json(&s.alpha, &stamped(C1, "main"), &["whoami"])?;
    assert_eq!(keyed["session"], json!({"key": X, "keyed_by": "app", "app_session": X, "why": null}));
    let nested = s.json(&s.alpha, &stamped(NESTED, "main"), &["whoami"])?;
    assert_eq!(
        nested["session"]["why"],
        format!("the desktop app's record of the session {X} does not list this conversation")
    );
    let text = s.text(&s.alpha, &stamped(NESTED, "main"), &["whoami", "--format", "text"])?;
    assert!(text.contains("does not list this conversation"), "{text}");
    let terminal = s.json(&s.alpha, &[("FWD_CLAUDE_SESSION", C3), ("FWD_CLAUDE_AGENT", "main")], &["whoami"])?;
    assert_eq!(terminal["session"], json!({"key": C3, "keyed_by": "conversation", "app_session": null, "why": null}));
    Ok(())
}

/// A command the plugin did not stamp in a bound session reads, and `fwd whoami` says on standard
/// error that it acts as no one there, naming the session by its key.
#[test]
fn an_unstamped_whoami_in_a_bound_session_names_the_session_by_its_key() -> Result<()> {
    let s = Scratch::new()?;
    s.app_lists(C1, &[])?;
    s.json(&s.alpha, &stamped(C1, "main"), &["principal", "add", "lead-sam", "--role", "lead"])?;
    let unstamped = [("CLAUDE_CODE_SESSION_ID", C1), ("CLAUDE_CODE_HOST_SESSION_ID", X)];
    let (whoami, said) = s.json_saying(&s.alpha, &unstamped, &["whoami"])?;
    assert_eq!(whoami["principal"], Value::Null);
    assert!(
        said.contains(&format!(
            "fwd: this command runs in the Claude Code session {X}, whose agents act as themselves (@lead-sam"
        )),
        "{said}"
    );
    Ok(())
}

/// A principal bound under a conversation of the session after fwd recorded it, as an older build
/// binds one, is moved to the key by the agent's next command, which finds no principal there, and
/// the agent acts as it.
#[tokio::test(flavor = "multi_thread")]
async fn the_agents_next_command_moves_a_principal_bound_since_under_its_conversation() -> Result<()> {
    let s = Scratch::new()?;
    s.app_lists(C1, &[])?;
    s.json(&s.alpha, &stamped(C1, "main"), &["whoami"])?;
    let client = s.client().await?;
    let older_build = format!("claude-code:{C1}/main");
    client
        .while_writing(async {
            ops::add_principal(&client.graph, "lead-late", Some(AgentRole::Lead), None, None, None, Some(&older_build))
                .await
        })
        .await?;
    let now = s.json(&s.alpha, &stamped(C1, "main"), &["whoami"])?;
    assert_eq!(now["principal"]["handle"], "lead-late", "{now}");
    assert_eq!(s.principal("lead-late")?["subject"], format!("claude-code:{X}/main"));
    Ok(())
}

/// Binds two principals of alpha that are not retired, `impl-one` and `impl-two`, to the subagent
/// `a1` of the session, as two first commands at once can leave them, and gives its subject.
async fn two_bound_to_one_agent(s: &Scratch) -> Result<String> {
    s.app_lists(C1, &[])?;
    s.json(&s.alpha, &stamped(C1, "a1"), &["principal", "add", "impl-one", "--role", "implementer"])?;
    let client = s.client().await?;
    let subject = format!("claude-code:{X}/a1");
    client
        .while_writing(async {
            ops::add_principal(
                &client.graph,
                "impl-two",
                Some(AgentRole::Implementer),
                None,
                None,
                None,
                Some(&subject),
            )
            .await
        })
        .await?;
    Ok(subject)
}

/// Two principals that are not retired bound to one agent, as two first commands at once that carry
/// different conversations of a session can leave them: every stamped command of the agent is
/// refused before it runs, `fwd principal retire` too, with a sentence that lists the two and says
/// who retires one. The command the sentence gives the agent itself, taken from the sentence with
/// the two ids put in, is one the plugin's hook leaves alone, where it stamps the same command
/// without `env`; run as the agent types it, with `--as` naming the one it is, it retires the
/// other, and the agent acts as the one it named.
#[tokio::test(flavor = "multi_thread")]
async fn an_agent_two_principals_that_are_not_retired_are_bound_to_is_told_who_retires_one() -> Result<()> {
    let s = Scratch::new()?;
    let subject = two_bound_to_one_agent(&s).await?;
    let id = |handle: &str| -> Result<String> {
        let id = s.principal(handle)?["id"].as_str().ok_or_else(|| anyhow!("no id for {handle}"))?.to_string();
        Ok(id[..8].to_string())
    };
    let (one, two) = (id("impl-one")?, id("impl-two")?);

    let refused = s.refusal(&s.alpha, &stamped(C1, "a1"), &["principal", "retire", &two])?;
    let mut listed = [&one, &two].map(|id| format!("{id} (implementer)"));
    listed.sort();
    let sentence = format!("2 principals of this project that are not retired are bound to the agent {subject}, and a command acts as one, so each of its commands is refused, `fwd principal retire` too, until all but one of them are retired: the person or another agent retires the ones it is not (`fwd principal retire <id>`), or the agent itself does in a command the fwd plugin does not stamp, as one that starts with `env` is not, with `--as` naming the one it is (`env fwd --as <its id> principal retire <the other's id>`): {}", listed.join(", "));
    assert!(refused.contains(&sentence), "{refused}");
    assert_eq!(s.principal("impl-two")?["active"], true, "the refused command retired no one");

    let given = refused.split('`').find(|quoted| quoted.starts_with("env fwd "));
    let given = given.ok_or_else(|| anyhow!("the sentence gives the agent no command: {refused}"))?;
    assert!(given.contains("<its id>") && given.contains("<the other's id>"), "{given}");
    let typed = given.replace("<its id>", &one).replace("<the other's id>", &two);
    let bash = |command: &str| {
        json!({
            "session_id": C1,
            "agent_id": "a1",
            "hook_event_name": "PreToolUse",
            "tool_name": "Bash",
            "tool_input": {"command": command},
        })
    };
    assert_eq!(s.hook(&bash(&typed), &["session", "stamp"])?, "", "the hook leaves `{typed}` alone");
    let without_env = typed.strip_prefix("env ").ok_or_else(|| anyhow!("`{typed}` does not start with env"))?;
    let stamped_so: Value = serde_json::from_str(&s.hook(&bash(without_env), &["session", "stamp"])?)?;
    assert_eq!(stamped_so["hookSpecificOutput"]["permissionDecision"], "allow", "{stamped_so}");

    let unstamped = [("CLAUDE_CODE_SESSION_ID", C1), ("CLAUDE_CODE_HOST_SESSION_ID", X)];
    let ran = s.typed(&s.alpha, &unstamped, &typed)?.output()?;
    assert!(ran.status.success(), "`{typed}` failed: {}", String::from_utf8_lossy(&ran.stderr));
    assert_eq!(s.principal("impl-two")?["active"], false, "`{typed}` retired the other");
    let now = s.json(&s.alpha, &stamped(C1, "a1"), &["whoami"])?;
    assert_eq!(now["principal"]["handle"], "impl-one", "{now}");
    Ok(())
}

/// The way out an agent has of its own is in the refusal whichever read of a command it rises from:
/// `fwd context` run outside any project, which reads every project's principals, by an error and
/// by its one line under a deadline; and a command run from another project, which is placed where
/// the record it names is, and says so.
#[tokio::test(flavor = "multi_thread")]
async fn an_agents_own_way_out_is_said_whichever_read_refuses_it_for_its_two_principals() -> Result<()> {
    let s = Scratch::new()?;
    two_bound_to_one_agent(&s).await?;
    let task = s.json(&s.alpha, &[], &["task", "create", "Draw the panel"])?;
    let task = task["record"]["id"].as_str().ok_or_else(|| anyhow!("no id in {task}"))?.to_string();
    let outside = s.dir.path();
    let context = s.refusal(outside, &stamped(C1, "a1"), &["context"])?;
    let in_time = s.text(outside, &stamped(C1, "a1"), &["context", "--format", "text", "--timeout", "60"])?;
    let placed = s.refusal(&outside.join("beta"), &stamped(C1, "a1"), &["task", "start", &task])?;
    assert!(placed.contains("is from project `alpha`, so this command ran there"), "{placed}");
    for refused in [&context, &in_time, &placed] {
        assert!(refused.contains("2 principals of this project that are not retired"), "{refused}");
        assert!(refused.contains("`env fwd --as <its id> principal retire <the other's id>`"), "{refused}");
    }
    Ok(())
}

/// An agent of an issuer the command line knows no harness by, that two principals which are not retired
/// are bound to, is refused in the same words, less a way out of its own: Claude Code's agents have one,
/// a command starting with `env`, which their plugin does not stamp, and Codex's threads another.
#[tokio::test(flavor = "multi_thread")]
async fn an_agent_of_an_unknown_issuer_is_told_no_way_out_of_its_own() -> Result<()> {
    let s = Scratch::new()?;
    let client = s.client().await?;
    client
        .while_writing(async {
            for name in ["impl-one", "impl-two"] {
                let subject = Some("zed9:t1/t1");
                ops::add_principal(&client.graph, name, Some(AgentRole::Implementer), None, None, None, subject)
                    .await?;
            }
            anyhow::Ok(())
        })
        .await?;
    let refused = s.refusal(&s.alpha, &[], &["context", "--session", "zed9:t1"])?;
    let two = "2 principals of this project that are not retired are bound to the agent zed9:t1/t1";
    assert!(refused.contains(two), "{refused}");
    assert!(refused.contains("another agent retires the ones it is not (`fwd principal retire <id>`): "), "{refused}");
    assert!(!refused.contains("itself"), "{refused}");
    Ok(())
}

/// While a new conversation of a desktop session fwd knows is not listed by the app's record yet,
/// the hook of the session's own thread acts for no one, not for the principal FWD_AS names, as a
/// thread's hooks did before agents named themselves: its inbox hook leaves the person's
/// notification unread, rather than putting it into this agent's context.
#[test]
fn a_threads_hook_awaiting_the_app_acts_for_no_one() -> Result<()> {
    let s = Scratch::new()?;
    s.app_lists(C1, &[])?;
    s.json(&s.alpha, &stamped(C1, "main"), &["principal", "add", "lead-sam", "--role", "lead"])?;
    s.json(&s.alpha, &[], &["--as", "lead-sam", "ask", "--to", "tester", "Is the list kept?"])?;
    let person = [("FWD_AS", "tester")];
    s.text(&s.alpha, &person, &["--format", "json", "watch", "--count", "1", "--timeout", "60"])?;
    let batch = json!({"session_id": C2, "hook_event_name": "PostToolBatch", "tool_calls": []});
    let popped =
        s.hook_with(&batch, &person, &["inbox", "pop", "--format", "hook", "--hook-event", "PostToolBatch"])?;
    assert_eq!(popped, "", "the hook acts for no one");
    let unread = s.json(&s.alpha, &person, &["inbox", "--unread"])?;
    assert_eq!(unread.as_array().map(Vec::len), Some(1), "{unread}");
    Ok(())
}

/// An agent waiting for the app to write its new conversation down is refused a write with what
/// `fwd context` tells it then, not with the advice to name itself or take a principal over.
#[test]
fn a_write_awaiting_the_app_is_refused_with_what_context_says() -> Result<()> {
    let s = Scratch::new()?;
    s.app_lists(C1, &[])?;
    s.json(&s.alpha, &stamped(C1, "main"), &["principal", "add", "lead-sam", "--role", "lead"])?;
    let refused = s.refusal(&s.alpha, &stamped(C2, "main"), &["task", "create", "Too early"])?;
    let prefix = format!("this command runs as the agent claude-code:{C2}/main, which acts as no principal yet: ");
    let words = refused.trim().split_once(&prefix).map(|(_, words)| words.to_string());
    let words = words.unwrap_or_else(|| panic!("{refused}"));
    assert!(
        words.starts_with(&format!("this conversation runs inside the desktop session {X}, whose agents fwd knows")),
        "{words}"
    );
    assert!(!refused.contains("principal bind") && !refused.contains("take over"), "{refused}");
    let told = s.text(&s.alpha, &stamped(C2, "main"), &["context", "--format", "text"])?;
    assert!(told.trim().ends_with(&format!("; {words}")), "fwd context says the same: {told}");
    Ok(())
}

/// An unstamped write in a session is refused where the subject of a principal of the project cannot
/// be read, with that principal's name and short id, or its short id alone where its name cannot be
/// read either: fwd cannot say then that none of the session's agents is bound, which is what lets
/// such a command act as the person. With no such principal the same write is taken.
#[tokio::test(flavor = "multi_thread")]
async fn an_unstamped_write_is_refused_where_a_principals_subject_cannot_be_read() -> Result<()> {
    let s = Scratch::new()?;
    s.app_lists(C1, &[])?;
    s.json(&s.alpha, &[], &["--as", "impl-odd", "principal", "add", "impl-odd", "--role", "implementer"])?;
    let unstamped = [("CLAUDE_CODE_SESSION_ID", C1), ("CLAUDE_CODE_HOST_SESSION_ID", X)];
    s.json(&s.alpha, &unstamped, &["task", "create", "By the person"])?;
    let client = s.client().await?;
    let principals = ops::principals(&client.graph).await?;
    let odd = principals.iter().find(|p| p.handle().is_ok_and(|handle| handle == "impl-odd"));
    let odd = odd.expect("the principal made");
    let id = rules::short_id(&odd.id());
    for (of_the_name, whose) in [(false, format!("`@impl-odd` ({id})")), (true, id)] {
        client
            .while_writing(async {
                let trx = client.graph.begin();
                let record = trx.edit(odd)?;
                let (subject, handle) = (record.subject()?, record.handle()?);
                let property = if of_the_name { handle.property } else { subject.property };
                subject.backend.set(property, Some(ankurah::Value::I64(7)));
                Ok(trx.commit().await?)
            })
            .await?;
        let refused = s.refusal(&s.alpha, &unstamped, &["task", "create", "Unstamped"])?;
        let told = format!(
            "the subject of the principal {whose} cannot be read, so fwd cannot tell whether an agent of this session is bound to it"
        );
        assert!(refused.contains(&told) && refused.contains("invalid variant"), "{refused}");
    }
    Ok(())
}
