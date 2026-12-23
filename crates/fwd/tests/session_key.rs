//! A Claude Code session the desktop app hosts keeps its agents' principals across its
//! conversations (docs/DECISIONS.md, D276, D277 and D278; `fwd_core::session_key`): the CLI reads
//! the app's id for the session beside the conversation's id, from the plugin's stamp, from a
//! hook's environment or from an unstamped command's, and keys the session by it where the app's
//! own record of the session lists the conversation, which these tests write where the app keeps
//! it, under a scratch home folder. Each test runs the CLI against a scratch daemon of its own,
//! which hosts two projects, alpha and beta, that the person `tester` made.

use anyhow::{anyhow, Result};
use fwd_core::anchoring::git;
use fwd_core::daemon::{self, Autostart, Client};
use fwd_core::model::AgentRole;
use fwd_core::ops;
use fwd_core::project::{NamedProject, Paths};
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
    assert_eq!(view["principals"][0]["title"], "lead-sam", "{view}");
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
    assert!(printed.contains(&format!("claude-code:{NESTED}/main")) && !printed.contains("lead-sam"), "{printed}");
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

/// `fwd context --session` says the same of a session no principal is bound to whether it is named
/// by its key or by one of its conversations: the key says where it comes from, which the strings
/// named by do not.
#[test]
fn an_unbound_session_reads_the_same_by_its_key_and_by_its_conversation() -> Result<()> {
    let s = Scratch::new()?;
    s.app_lists(C1, &[])?;
    s.json(&s.alpha, &stamped(C1, "main"), &["whoami"])?;
    for format in ["text", "json"] {
        let by_key = s.text(&s.alpha, &[], &["context", "--session", X, "--format", format])?;
        let by_conversation = s.text(&s.alpha, &[], &["context", "--session", C1, "--format", format])?;
        assert_eq!(by_key, by_conversation, "{format}");
        assert!(!by_key.contains("--succeeds"), "{by_key}");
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

/// The back-out, before going back to a build from before the key: a session keyed and then
/// rewound has its principals put back under its latest conversation, where a command that carries
/// that conversation alone, as such a build's stamp does, finds them.
#[test]
fn the_back_out_leaves_each_principal_where_a_build_from_before_the_key_finds_it() -> Result<()> {
    let s = Scratch::new()?;
    s.app_lists(C1, &[])?;
    s.json(&s.alpha, &stamped(C1, "main"), &["principal", "add", "lead-sam", "--role", "lead"])?;
    s.app_lists(C2, &[C1])?;
    s.json(&s.alpha, &stamped(C2, "main"), &["whoami"])?;
    let undone = s.json(&s.alpha, &[], &["admin", "undo-session-keys"])?;
    assert_eq!(undone[0]["session"], X, "{undone}");
    assert_eq!(undone[0]["conversation"], C2, "{undone}");
    let back = json!({"project": "alpha", "principal": "lead-sam", "subject": format!("claude-code:{C2}/main")});
    assert_eq!((&undone[0]["moved"], &undone[0]["left_under_key"]), (&json!([back]), &json!([])), "{undone}");
    assert_eq!(s.principal("lead-sam")?["subject"], format!("claude-code:{C2}/main"));
    // Nothing is left to do: a second run prints nothing as text, and no session as JSON.
    assert_eq!(s.text(&s.alpha, &[], &["--format", "text", "admin", "undo-session-keys"])?.trim(), "");
    assert_eq!(s.json(&s.alpha, &[], &["admin", "undo-session-keys"])?, json!([]));
    let before_the_key = [("FWD_CLAUDE_SESSION", C2), ("FWD_CLAUDE_AGENT", "main")];
    assert_eq!(s.json(&s.alpha, &before_the_key, &["whoami"])?["principal"]["handle"], "lead-sam");
    // It holds while this build is still installed, whose hooks run at once.
    let held = s.json(&s.alpha, &stamped(C2, "main"), &["whoami"])?;
    assert_eq!(held["principal"]["handle"], "lead-sam", "{held}");
    let why = "`fwd admin undo-session-keys` undid this conversation's record";
    assert_eq!(held["session"], json!({"key": C2, "keyed_by": "conversation", "app_session": X, "why": why}));
    // The session's next conversation keys it again, with its principal.
    s.app_lists(C3, &[C1, C2])?;
    let again = s.json(&s.alpha, &stamped(C3, "main"), &["whoami"])?;
    assert_eq!(again["principal"]["handle"], "lead-sam", "{again}");
    assert_eq!(again["session"]["keyed_by"], "app");
    Ok(())
}

/// The back-out where another principal holds the place of the session's lead under the session's
/// latest conversation: the thread, told to wait after a rewind, named itself anyway, and the move
/// left that principal behind there. The back-out leaves the lead under the key, prints it as left
/// there and not as moved, and says on standard error who holds its place; a later run, which
/// moves nothing, prints and says the same again, since the lead is there still. A command that
/// carries the conversation alone, as a build from before the key stamps it, acts as the one that
/// holds the place, and at the session's next conversation, which keys it again, the thread acts as
/// the lead once more.
#[test]
fn the_back_out_says_which_principal_it_left_under_the_key_and_who_holds_its_place() -> Result<()> {
    let s = Scratch::new()?;
    s.app_lists(C1, &[])?;
    s.json(&s.alpha, &stamped(C1, "main"), &["principal", "add", "lead-sam", "--role", "lead"])?;
    s.json(&s.alpha, &stamped(C2, "main"), &["principal", "add", "impl-early", "--role", "implementer"])?;
    s.app_lists(C2, &[C1])?;
    assert_eq!(s.json(&s.alpha, &stamped(C2, "main"), &["whoami"])?["principal"]["handle"], "lead-sam");

    let (undone, said) = s.json_saying(&s.alpha, &[], &["admin", "undo-session-keys"])?;
    let under_key = format!("claude-code:{X}/main");
    let left = json!({
        "project": "alpha",
        "principal": "lead-sam",
        "subject": under_key,
        "kept_out_by": "impl-early",
        "why": "agent_taken",
    });
    assert_eq!(undone, json!([{"session": X, "conversation": C2, "moved": [], "left_under_key": [left]}]));
    let expected = format!("fwd: in project alpha, @lead-sam stays bound to {under_key}, under its session's key, since @impl-early is bound to the same agent under the session's latest conversation and is not retired: a build from before the key has the agent act as @impl-early, and no agent as @lead-sam\n");
    assert!(said.contains(&expected), "{said}");
    let (later, said_later) = s.json_saying(&s.alpha, &[], &["admin", "undo-session-keys"])?;
    assert_eq!(later, undone);
    assert!(said_later.contains(&expected), "{said_later}");
    let before_the_key = [("FWD_CLAUDE_SESSION", C2), ("FWD_CLAUDE_AGENT", "main")];
    assert_eq!(s.json(&s.alpha, &before_the_key, &["whoami"])?["principal"]["handle"], "impl-early");
    s.app_lists(C3, &[C1, C2])?;
    let again = s.json(&s.alpha, &stamped(C3, "main"), &["whoami"])?;
    assert_eq!(again["principal"]["handle"], "lead-sam", "{again}");
    Ok(())
}

/// The back-out run where the lead is bound under the key of a session whose records are all
/// undone, so that a command stamped as a build from before the key stamps it acts as no one. A
/// command of a running session leaves its principal so when it runs between a back-out's move of
/// the principal and its undoing of the session's record, and moves the principal to the key
/// again; this test binds the lead there through a client, since no command of this build does it
/// alone. The next run of the back-out puts the lead back and prints it, the command stamped as
/// the older build stamps it acts as the lead, and the run after prints no session.
#[tokio::test(flavor = "multi_thread")]
async fn a_later_back_out_puts_back_a_principal_bound_under_the_key_of_a_session_undone_before() -> Result<()> {
    let s = Scratch::new()?;
    s.app_lists(C1, &[])?;
    s.json(&s.alpha, &stamped(C1, "main"), &["principal", "add", "lead-sam", "--role", "lead"])?;
    s.json(&s.alpha, &[], &["admin", "undo-session-keys"])?;
    let client = s.client().await?;
    client
        .while_writing(async {
            let principals = ops::principals(&client.graph).await?;
            let lead = principals.iter().find(|p| p.handle().is_ok_and(|handle| handle == "lead-sam"));
            let trx = client.graph.begin();
            trx.edit(lead.ok_or_else(|| anyhow!("no lead-sam"))?)?
                .subject()?
                .set(&Some(format!("claude-code:{X}/main")))?;
            anyhow::Ok(trx.commit().await?)
        })
        .await?;
    let before_the_key = [("FWD_CLAUDE_SESSION", C1), ("FWD_CLAUDE_AGENT", "main")];
    assert_eq!(s.json(&s.alpha, &before_the_key, &["whoami"])?["principal"], Value::Null);

    let back = json!({"project": "alpha", "principal": "lead-sam", "subject": format!("claude-code:{C1}/main")});
    let put_back = json!([{"session": X, "conversation": C1, "moved": [back], "left_under_key": []}]);
    assert_eq!(s.json(&s.alpha, &[], &["admin", "undo-session-keys"])?, put_back);
    assert_eq!(s.json(&s.alpha, &before_the_key, &["whoami"])?["principal"]["handle"], "lead-sam");
    assert_eq!(s.json(&s.alpha, &[], &["admin", "undo-session-keys"])?, json!([]));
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
    let id = |handle: &str| -> Result<String> {
        let id = s.principal(handle)?["id"].as_str().ok_or_else(|| anyhow!("no id for {handle}"))?.to_string();
        Ok(id[..8].to_string())
    };
    let (one, two) = (id("impl-one")?, id("impl-two")?);

    let refused = s.refusal(&s.alpha, &stamped(C1, "a1"), &["principal", "retire", &two])?;
    assert!(
        refused.contains(&format!("2 principals of this project that are not retired are bound to the Claude Code agent {subject}"))
            && refused.contains("or the agent itself does in a command the fwd plugin does not stamp, as one that starts with `env` is not, with `--as` naming the one it is")
            && refused.contains(&format!("{one} (implementer)"))
            && refused.contains(&format!("{two} (implementer)")),
        "{refused}"
    );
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
    let prefix =
        format!("this command runs as the Claude Code agent claude-code:{C2}/main, which acts as no principal yet: ");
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
