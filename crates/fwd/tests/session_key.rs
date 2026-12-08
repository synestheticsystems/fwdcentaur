//! A Claude Code session the desktop app hosts keeps its agents' principals across its
//! conversations (docs/DECISIONS.md, D276 and D277; `fwd_core::session_key`): the CLI reads the
//! app's id for the session beside the conversation's id, from the plugin's stamp, from a hook's
//! environment or from an unstamped command's, and keys the session by it where the app's own record
//! of the session lists the conversation, which these tests write where the app keeps it, under a
//! scratch home folder. Each test runs the CLI against a scratch daemon of its own, which hosts two
//! projects, alpha and beta, that the person `tester` made.

use anyhow::{anyhow, Result};
use fwd_core::anchoring::git;
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The app's id for the session.
const X: &str = "local_2b5d1f5a-66c8-4826-b823-26ed94dd90a3";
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
    /// `current` and its earlier ones `prior`, with fields fwd does not read.
    fn app_lists(&self, current: &str, prior: &[&str]) -> Result<()> {
        let folder = self.dir.path().join("home/Library/Application Support/Claude/claude-code-sessions/account/org");
        std::fs::create_dir_all(&folder)?;
        let record = json!({
            "sessionId": X,
            "cliSessionId": current,
            "priorCliSessionIds": prior,
            "lastActivityAt": 1_796_690_607_163_i64,
            "title": "a session",
        });
        Ok(std::fs::write(folder.join(format!("{X}.json")), record.to_string())?)
    }

    /// `fwd <args>` in `dir`, reaching this scratch daemon only, its home folder this scratch's,
    /// with none of the caller's settings that would choose another project, principal, agent or
    /// session, and `env` besides.
    fn command(&self, dir: &Path, env: &[(&str, &str)], args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_fwd"));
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
            "FWD_CLAUDE_HOST_SESSION",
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
        let conversation = input["session_id"].as_str().ok_or_else(|| anyhow!("no session_id in {input}"))?;
        let env = [("CLAUDE_CODE_SESSION_ID", conversation), ("CLAUDE_CODE_HOST_SESSION_ID", X)];
        let mut child = self
            .command(&self.alpha, &env, args)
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
    [("FWD_CLAUDE_SESSION", conversation), ("FWD_CLAUDE_AGENT", agent), ("FWD_CLAUDE_HOST_SESSION", X)]
}

/// The rewind: the lead and a subagent named in the first conversation act as themselves in the
/// next, and `fwd prime --session` and the session view print the same whichever of the session's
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

    let primed: Vec<String> = [C1, C2, X]
        .iter()
        .map(|named| s.text(&s.alpha, &[], &["prime", "--session", named, "--format", "text"]))
        .collect::<Result<_>>()?;
    assert!(primed[0].contains("lead-sam") && primed[0].contains("Keep the session"), "{}", primed[0]);
    assert_eq!(primed[1], primed[0], "by the later conversation");
    assert_eq!(primed[2], primed[0], "by the key");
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
/// primes the session's principal, the app's record vouching for it; a conversation the record
/// does not list is keyed by its own id, and primes no one.
#[test]
fn the_start_hook_of_a_new_conversation_primes_the_sessions_principal() -> Result<()> {
    let s = Scratch::new()?;
    s.app_lists(C1, &[])?;
    s.json(&s.alpha, &stamped(C1, "main"), &["principal", "add", "lead-sam", "--role", "lead"])?;
    s.app_lists(C3, &[C1])?;
    let start =
        |conversation: &str| json!({"session_id": conversation, "hook_event_name": "SessionStart", "source": "clear"});
    let primed = s.hook(&start(C3), &["prime", "--format", "hook", "--timeout", "10"])?;
    assert!(primed.contains("lead-sam"), "{primed}");
    let unlisted = s.hook(&start(NESTED), &["prime", "--format", "hook", "--timeout", "10"])?;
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

/// An engine an agent starts from inside the session inherits its app id, with a conversation of
/// its own the app's record does not list: it is not the session, and is keyed by its own
/// conversation, as an unknown conversation named to `fwd prime --session` is.
#[test]
fn an_engine_started_from_inside_the_session_is_not_the_session() -> Result<()> {
    let s = Scratch::new()?;
    s.app_lists(C1, &[])?;
    s.json(&s.alpha, &stamped(C1, "main"), &["principal", "add", "lead-sam", "--role", "lead"])?;
    let nested = s.json(&s.alpha, &stamped(NESTED, "main"), &["whoami"])?;
    assert_eq!(nested["principal"], Value::Null, "{nested}");
    assert_eq!(nested["subject"], format!("claude-code:{NESTED}/main"));
    let primed = s.text(&s.alpha, &[], &["prime", "--session", NESTED, "--format", "text"])?;
    assert!(primed.contains(&format!("claude-code:{NESTED}/main")) && !primed.contains("lead-sam"), "{primed}");
    Ok(())
}

/// An agent of a session fwd keeps across its conversations that no principal is bound to yet is
/// new to fwd, since a rewind or a `/clear` kept its session's principals: `fwd prime` tells it to
/// name itself, and never to succeed another, which an agent keyed by its own conversation is still
/// told, as a relaunch in a terminal may need.
#[test]
fn an_unbound_agent_of_a_kept_session_is_not_told_to_succeed_another() -> Result<()> {
    let s = Scratch::new()?;
    s.app_lists(C1, &[])?;
    let kept = s.text(&s.alpha, &stamped(C1, "main"), &["prime", "--format", "text"])?;
    assert!(kept.contains(&format!("claude-code:{X}/main")) && kept.contains("name yourself"), "{kept}");
    assert!(!kept.contains("--succeeds"), "{kept}");
    let own = s.text(&s.alpha, &stamped(NESTED, "main"), &["prime", "--format", "text"])?;
    assert!(own.contains(&format!("claude-code:{NESTED}/main")) && own.contains("--succeeds"), "{own}");
    Ok(())
}
