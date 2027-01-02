//! A command typed in the shell of a Codex thread, which carries the two variables Codex sets for every
//! command a thread runs (`crates/fwd/src/codex/shell.rs`): whom it acts as in the project it runs in,
//! the two commands by which a thread gets a principal, and the commands that are no thread's. Where a
//! command is given a name to act as, or is no thread's, it is held to answer, to the byte, as the same
//! command run from a shell without the variables, but for what the thread is told of itself (told.rs).
//! What a command given no name meets while the thread is no principal at work is in bare.rs, what a
//! thread's own `fwd context` shows in context.rs, what an agent bound in another project alone is answered in
//! elsewhere.rs, what its command given `--format hook` does in hook.rs,
//! and what a shell that names but half a thread is refused in half.rs. Each test runs the CLI against a
//! scratch daemon of its own, which hosts two projects, alpha and beta, that the person `tester` made, and
//! reads what the command itself says on standard error, not its node's log (node_log.rs). The same threads
//! at the daemon's MCP endpoint are in mcp.rs.

mod bare;
mod context;
mod elsewhere;
#[path = "../common/environment.rs"]
mod environment;
mod half;
mod hook;
mod node_log;
mod told;

use anyhow::{anyhow, Result};
use fwd_core::anchoring::git;
use fwd_core::daemon::{self, Autostart, Client};
use fwd_core::model::AgentRole;
use fwd_core::project::{NamedProject, Paths};
use fwd_core::{ops, session_key};
use serde_json::{json, Value};
use std::ffi::OsStr;
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The thread at the root of a session tree, which is its own session, and one it spawned.
const ROOT: &str = "0000aaaa-0000-7000-8000-00000000000a";
const SPAWNED: &str = "0000bbbb-0000-7000-8000-00000000000b";
/// A root thread of another session.
const OTHER: &str = "0000cccc-0000-7000-8000-00000000000c";

/// Reads that answer alike however often they are run, each about whoever runs it or about the graph.
const READS: &[&[&str]] = &[
    &["whoami"],
    &["context"],
    &["inbox", "--unread"],
    &["task", "list"],
    &["task", "list", "--mine"],
    &["task", "next"],
    &["principal", "list", "--all"],
    &["memory", "list"],
    &["session", "stop-check"],
];

/// The environment of a command typed in the shell of `thread`, of the session tree of `session`.
fn shell<'a>(session: &'a str, thread: &'a str) -> [(&'static str, &'a str); 2] {
    [("CODEX_SESSION_ID", session), ("CODEX_THREAD_ID", thread)]
}

fn subject(session: &str, thread: &str) -> String {
    format!("codex:{session}/{thread}")
}

/// How a command ended, and what it printed.
#[derive(Debug, PartialEq)]
struct Ended {
    status: Option<i32>,
    out: String,
    /// What it said on standard error, without the lines of its node's log ([`node_log`]).
    err: String,
}

impl Ended {
    /// Runs `command`, with nothing on its standard input.
    fn of(mut command: Command) -> Result<Ended> {
        Ended::from(command.stdin(Stdio::null()).output()?)
    }

    fn from(out: std::process::Output) -> Result<Ended> {
        Ok(Ended {
            status: out.status.code(),
            out: String::from_utf8(out.stdout)?,
            err: node_log::without_it(&String::from_utf8(out.stderr)?),
        })
    }
}

/// The one command line `said` prints between backticks that holds `part`.
fn printed<'a>(said: &'a str, part: &str) -> Result<&'a str> {
    match said.split('`').filter(|piece| piece.starts_with("fwd ") && piece.contains(part)).collect::<Vec<_>>()[..] {
        [one] => Ok(one),
        _ => Err(anyhow!("not one command with {part} in: {said}")),
    }
}

/// A scratch folder holding a daemon's runtime and data folders, a checkout of each of its two
/// projects, and the home folder a Claude Code session's record is read under. The daemon is stopped
/// when the test ends.
struct Scratch {
    dir: tempfile::TempDir,
    alpha: PathBuf,
    beta: PathBuf,
}

impl Scratch {
    fn new() -> Result<Scratch> {
        let dir = tempfile::tempdir()?;
        let (alpha, beta) = (dir.path().join("alpha"), dir.path().join("beta"));
        let s = Scratch { dir, alpha, beta };
        s.makes_project(&s.alpha, "alpha")?;
        s.makes_project(&s.beta, "beta")?;
        Ok(s)
    }

    /// Makes the project `name` of a new checkout in `root`, as the person `tester`.
    fn makes_project(&self, root: &Path, name: &str) -> Result<()> {
        std::fs::create_dir_all(root)?;
        git(root, &["init", "-q", "-b", "main"])?;
        let folder = root.file_name().unwrap_or_default().to_string_lossy().into_owned();
        git(root, &["remote", "add", "origin", &format!("git@example.com:t/{folder}.git")])?;
        self.json(root, &[], &["init", "--name", name, "--handle", "tester"])?;
        Ok(())
    }

    /// `fwd --format <format> <args>` in `dir`, reaching this scratch daemon only, with `env` and
    /// nothing else that says who runs it.
    fn command(&self, dir: &Path, format: &str, env: &[(&str, &str)], args: &[&str]) -> Command {
        let mut command = self.reaching(env!("CARGO_BIN_EXE_fwd"), dir, env);
        command.args(["--format", format]).args(args);
        command
    }

    /// The program `program` in `dir`, whose fwd commands reach this scratch daemon only, with `env` and
    /// nothing else that says who runs it.
    fn reaching(&self, program: &str, dir: &Path, env: &[(&str, &str)]) -> Command {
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
        command.envs(env.iter().copied());
        command
    }

    fn ended(&self, dir: &Path, format: &str, env: &[(&str, &str)], args: &[&str]) -> Result<Ended> {
        Ended::of(self.command(dir, format, env, args))
    }

    /// How `fwd --format hook <args>` ends in alpha as a hook of the own thread of the Claude Code session
    /// `session` runs it, which hands it the session on standard input, with `env`.
    fn claudes_hook(&self, session: &str, env: &[(&str, &str)], args: &[&str]) -> Result<Ended> {
        let mut command = self.command(&self.alpha, "hook", env, args);
        let mut hook = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
        let input = json!({"session_id": session, "hook_event_name": "PostToolBatch"});
        hook.stdin.take().ok_or_else(|| anyhow!("no stdin"))?.write_all(input.to_string().as_bytes())?;
        Ended::from(hook.wait_with_output()?)
    }

    /// How the command line `printed`, which fwd printed for its reader to run, ends when it is typed in a
    /// shell in `dir` as it was printed.
    fn typed(&self, dir: &Path, env: &[(&str, &str)], printed: &str) -> Result<Ended> {
        let fwds = Path::new(env!("CARGO_BIN_EXE_fwd")).parent().ok_or_else(|| anyhow!("no folder"))?;
        let path = format!("{}:{}", fwds.display(), std::env::var("PATH").unwrap_or_default());
        let mut shell = self.reaching("/bin/sh", dir, env);
        shell.env("PATH", path).args(["-c", printed]);
        Ended::of(shell)
    }

    /// The JSON `fwd <args>` prints, which must succeed.
    fn json(&self, dir: &Path, env: &[(&str, &str)], args: &[&str]) -> Result<Value> {
        let ended = self.ended(dir, "json", env, args)?;
        if ended.status != Some(0) {
            return Err(anyhow!("fwd {} failed: {}", args.join(" "), ended.err));
        }
        Ok(serde_json::from_str(&ended.out)?)
    }

    /// The standard error of `fwd <args>` in alpha, which must fail.
    fn refusal(&self, env: &[(&str, &str)], args: &[&str]) -> Result<String> {
        let ended = self.ended(&self.alpha, "json", env, args)?;
        if ended.status == Some(0) {
            return Err(anyhow!("fwd {} succeeded: {}", args.join(" "), ended.out));
        }
        Ok(ended.err)
    }

    /// The name of the principal `fwd whoami` in `dir` gives, and the subject it says.
    fn whoami(&self, dir: &Path, env: &[(&str, &str)]) -> Result<(Value, Value)> {
        let me = self.json(dir, env, &["whoami"])?;
        Ok((me["principal"]["handle"].clone(), me["subject"].clone()))
    }

    /// The principals of alpha whose name is `handle`, as `fwd principal list` gives them.
    fn principals(&self, handle: &str) -> Result<Vec<Value>> {
        let all = self.json(&self.alpha, &[], &["principal", "list", "--all"])?;
        let all = all.as_array().cloned().ok_or_else(|| anyhow!("no list: {all}"))?;
        Ok(all.into_iter().filter(|p| p["handle"] == handle).collect())
    }

    /// The first principal of alpha whose name is `handle`.
    fn principal(&self, handle: &str) -> Result<Value> {
        self.principals(handle)?.into_iter().next().ok_or_else(|| anyhow!("no principal {handle}"))
    }

    /// Makes the principal `name` of alpha from a shell that is no agent's, bound to nothing.
    fn unbound(&self, name: &str, role: &str) -> Result<()> {
        self.json(&self.alpha, &[], &["--as", name, "principal", "add", name, "--role", role])?;
        assert_eq!(self.principal(name)?["subject"], Value::Null);
        Ok(())
    }

    /// The subject of the implementer `name` that `fwd principal add`, run in alpha with `env` after
    /// `options`, adds.
    fn adds(&self, env: &[(&str, &str)], options: &[&str], name: &str) -> Result<Value> {
        let add = [options, &["principal", "add", name, "--role", "implementer"]].concat();
        Ok(self.json(&self.alpha, env, &add)?["record"]["subject"].clone())
    }

    /// Who filed the task that `fwd task create`, run in alpha with `env` after `options`, makes: the
    /// id of a principal.
    fn files_as(&self, env: &[(&str, &str)], options: &[&str]) -> Result<Value> {
        let made = self.json(&self.alpha, env, &[options, &["task", "create", "A task"]].concat())?;
        Ok(made["record"]["created_by"].clone())
    }

    /// Asserts that `fwd <args>` in `dir` ends and prints the same with `env` as with `env` and the
    /// variables of `thread`, but for what the thread is told of itself: the thread `fwd whoami` says,
    /// and the line on how it becomes the principal it acts as by name.
    fn same_from(&self, dir: &Path, thread: [(&str, &str); 2], env: &[(&str, &str)], args: &[&str]) -> Result<()> {
        let without = self.ended(dir, "json", env, args)?;
        let mut with = self.ended(dir, "json", &[env, &thread].concat(), args)?;
        let hint = |line: &&str| line.starts_with("fwd: @") && line.contains(" is bound to no agent. ");
        with.err = with.err.split_inclusive('\n').filter(|line| !hint(line)).collect();
        if args.last() == Some(&"whoami") && with.status == Some(0) {
            let untold = |out: &str| -> Result<Value> {
                let mut me: Value = serde_json::from_str(out)?;
                me["codex_thread"].take();
                Ok(me)
            };
            assert_eq!(untold(&with.out)?, untold(&without.out)?);
            with.out = without.out.clone();
        }
        assert_eq!(with, without, "fwd {}", args.join(" "));
        Ok(())
    }

    /// A client of alpha, holding its graph, for what no command makes or says.
    async fn client(&self) -> Result<Client> {
        let shown = self.json(&self.alpha, &[], &["project", "show"])?;
        let project = NamedProject {
            id: shown["id"].as_str().ok_or_else(|| anyhow!("no id in {shown}"))?.parse()?,
            name: shown["name"].as_str().unwrap_or_default().to_string(),
        };
        let paths = Paths { runtime_dir: self.dir.path().join("run"), data_dir: self.dir.path().join("data") };
        daemon::ensure_daemon(&paths, &project, Autostart::Never).await
    }

    /// Binds a second principal at work, `name`, to `subject` in alpha, which no command does.
    async fn bind_beside(&self, name: &str, subject: &str) -> Result<()> {
        let client = self.client().await?;
        let role = Some(AgentRole::Implementer);
        let adding = ops::add_principal(&client.graph, name, role, None, None, None, Some(subject));
        client.while_writing(adding).await?;
        Ok(())
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = self.command(self.dir.path(), "json", &[], &["daemon", "stop"]).output();
    }
}

/// A thread names itself by `fwd principal add` with no `--as`, and its bare commands then act as that
/// principal: what it writes is the principal's, and `fwd context` reads what the principal holds. A
/// thread it spawned is an agent of its own beside it.
#[test]
fn a_thread_that_named_itself_acts_as_its_principal_with_no_name_typed() -> Result<()> {
    let s = Scratch::new()?;
    for (thread, name, role) in [(ROOT, "lead-zed", "lead"), (SPAWNED, "impl-zed", "implementer")] {
        let env = shell(ROOT, thread);
        let made = s.json(&s.alpha, &env, &["principal", "add", name, "--role", role])?;
        assert_eq!(made["record"]["subject"], subject(ROOT, thread), "{made}");
        assert_eq!(s.whoami(&s.alpha, &env)?, (json!(name), json!(subject(ROOT, thread))));
        assert_eq!(s.files_as(&env, &[])?, s.principal(name)?["id"]);
        let task = s.json(&s.alpha, &env, &["task", "create", &format!("Held by {name}")])?;
        let id = task["record"]["id"].as_str().ok_or_else(|| anyhow!("no id in {task}"))?;
        s.json(&s.alpha, &env, &["task", "start", id])?;
        let context = s.ended(&s.alpha, "text", &env, &["context"])?;
        assert!(context.out.contains(&format!("Held by {name}")), "{context:?}");
    }
    Ok(())
}

/// Two principals at work bound to one thread: a bare command is refused as any such agent's is, since
/// it cannot choose, with the way out a thread has of its own and no word of Claude Code's. One with a
/// name typed runs, and so the thread retires the one it is not.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_two_principals_at_work_are_bound_to_runs_only_with_a_name() -> Result<()> {
    let s = Scratch::new()?;
    let env = shell(ROOT, ROOT);
    s.json(&s.alpha, &env, &["principal", "add", "impl-one", "--role", "implementer"])?;
    s.bind_beside("impl-two", &subject(ROOT, ROOT)).await?;
    let bare: [&[&str]; 4] = [&["whoami"], &["context"], &["search", "lanterns"], &["task", "create", "x"]];
    for args in bare {
        let refused = s.refusal(&env, args)?;
        assert!(refused.contains("2 principals of this project that are not retired are bound to"), "{refused}");
        let its_own = "or the thread itself does from its shell, where a command given `--as` is not refused, naming the one it is (`fwd --as <its id> principal retire <the other's id>`): ";
        assert!(refused.contains(its_own) && !refused.contains("env fwd"), "{refused}");
    }
    s.same_from(&s.alpha, env, &[], &["--as", "impl-two", "whoami"])?;
    assert_eq!(s.files_as(&env, &["--as", "impl-two"])?, s.principal("impl-two")?["id"]);
    let id = |name: &str| -> Result<String> { Ok(s.principal(name)?["id"].as_str().unwrap_or_default().to_string()) };
    let (one, two) = (id("impl-one")?, id("impl-two")?);
    s.json(&s.alpha, &env, &["--as", &one, "principal", "retire", &two])?;
    assert_eq!(s.whoami(&s.alpha, &env)?, (json!("impl-one"), json!(subject(ROOT, ROOT))));
    Ok(())
}

/// `--as`, typed or given by FWD_AS, names whom a thread's command acts as, as in any shell: whether
/// the thread is bound to that principal, to another or to none, and whoever the name is, a principal
/// bound to nothing, a person or nobody at all.
#[test]
fn a_principal_named_is_acted_as_whoever_the_thread_is_bound_to() -> Result<()> {
    let s = Scratch::new()?;
    s.json(&s.alpha, &shell(ROOT, ROOT), &["principal", "add", "lead-zed", "--role", "lead"])?;
    s.json(&s.alpha, &shell(ROOT, SPAWNED), &["principal", "add", "impl-zed", "--role", "implementer"])?;
    s.unbound("lead-old", "lead")?;
    for thread in [shell(ROOT, ROOT), shell(ROOT, SPAWNED), shell(OTHER, OTHER)] {
        for name in ["lead-zed", "lead-old", "tester", "nobody"] {
            s.same_from(&s.alpha, thread, &[], &["--as", name, "whoami"])?;
            s.same_from(&s.alpha, thread, &[("FWD_AS", name)], &["context"])?;
        }
        let old = s.principal("lead-old")?["id"].clone();
        assert_eq!(s.files_as(&thread, &["--as", "lead-old"])?, old);
        assert_eq!(s.files_as(&[&thread[..], &[("FWD_AS", "lead-old")]].concat(), &[])?, old);
    }
    for args in READS {
        s.same_from(&s.alpha, shell(ROOT, ROOT), &[], &[&["--as", "tester"][..], args].concat())?;
    }
    assert_eq!(s.principal("lead-old")?["subject"], Value::Null, "acting as a principal binds it to nothing");
    Ok(())
}

/// A lead that worked by a typed `--as` binds its principal to its thread, once, and its bare commands
/// act as it from then on.
#[test]
fn a_thread_binds_the_principal_it_worked_as_by_name() -> Result<()> {
    let s = Scratch::new()?;
    let env = shell(ROOT, ROOT);
    s.unbound("lead-old", "lead")?;
    let bound = s.json(&s.alpha, &env, &["--as", "lead-old", "principal", "bind", "lead-old"])?;
    assert_eq!(bound["subject"], subject(ROOT, ROOT), "{bound}");
    assert_eq!(s.whoami(&s.alpha, &env)?, (json!("lead-old"), json!(subject(ROOT, ROOT))));
    assert_eq!(s.files_as(&env, &[])?, s.principal("lead-old")?["id"]);
    Ok(())
}

/// Each refusal of `fwd principal bind` a thread can meet, after which every principal is bound to what
/// it was.
#[tokio::test(flavor = "multi_thread")]
async fn a_bind_is_refused_by_the_rules_every_agents_is() -> Result<()> {
    let s = Scratch::new()?;
    let (free, lead) = (shell(OTHER, OTHER), shell(ROOT, ROOT));
    s.json(&s.alpha, &lead, &["principal", "add", "lead-zed", "--role", "lead"])?;
    for (name, role) in [("lead-old", "lead"), ("impl-old", "implementer"), ("impl-succeeded", "implementer")] {
        s.unbound(name, role)?;
    }
    s.json(&s.alpha, &[], &["--as", "impl-next", "principal", "add", "impl-next", "--succeeds", "impl-succeeded"])?;
    let refused = |env: &[(&str, &str)], typed: Option<&str>, name: &str, why: &str| -> Result<()> {
        let typed: Vec<&str> = typed.map(|typed| vec!["--as", typed]).unwrap_or_default();
        let before = s.json(&s.alpha, &[], &["principal", "list", "--all"])?;
        let refusal = s.refusal(env, &[&typed[..], &["principal", "bind", name]].concat())?;
        assert!(refusal.contains(why), "bind {name}, {typed:?}: {refusal}");
        assert_eq!(s.json(&s.alpha, &[], &["principal", "list", "--all"])?, before);
        Ok(())
    };
    refused(&free, Some("nobody"), "nobody", "no principal of this project is named `nobody`")?;
    refused(&free, None, "impl-old", "so it is said twice")?;
    refused(&free, Some("lead-old"), "impl-old", "so it is said twice")?;
    refused(&[&free[..], &[("FWD_AS", "impl-old")]].concat(), None, "impl-old", "so it is said twice")?;
    refused(&free, Some("tester"), "tester", "`@tester` is a person")?;
    refused(&free, Some("impl-succeeded"), "impl-succeeded", "was succeeded by @impl-next")?;
    refused(&free, Some("lead-zed"), "lead-zed", "`@lead-zed` is bound to another agent")?;
    refused(&lead, Some("impl-old"), "impl-old", "which is @lead-zed already, and a subject binds one principal")?;
    refused(&shell(ROOT, SPAWNED), Some("lead-old"), "lead-old", "has a lead already, @lead-zed")?;
    s.bind_beside("impl-two", &subject(ROOT, ROOT)).await?;
    refused(&lead, Some("impl-old"), "impl-old", "2 principals of this project that are not retired")?;

    let gone = shell(ROOT, SPAWNED);
    s.json(&s.alpha, &gone, &["principal", "add", "impl-gone", "--role", "implementer"])?;
    s.json(&s.alpha, &gone, &["principal", "retire", "impl-gone"])?;
    refused(&gone, Some("impl-old"), "impl-old", "`@impl-gone` is retired")
}

/// `fwd principal add` with a name to act as makes a principal bound to nothing, as from any shell,
/// whoever the thread is bound to.
#[test]
fn a_principal_added_by_name_is_bound_to_nothing() -> Result<()> {
    let s = Scratch::new()?;
    let env = shell(ROOT, ROOT);
    assert_eq!(s.adds(&env, &["--as", "impl-a"], "impl-a")?, Value::Null);
    assert_eq!(s.adds(&env, &[], "impl-zed")?, subject(ROOT, ROOT));
    assert_eq!(s.adds(&env, &["--as", "impl-b"], "impl-b")?, Value::Null);
    assert_eq!(s.adds(&[&env[..], &[("FWD_AS", "impl-c")]].concat(), &[], "impl-c")?, Value::Null);
    Ok(())
}

/// With no name to act as, `fwd principal add` is the thread's own: it names the thread, and by the same
/// name adds it again, whether it is at work or has retired, when it comes back. While two at work are
/// bound to the thread it is refused as its every command is.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_names_itself_and_adds_itself_again_by_its_name() -> Result<()> {
    let s = Scratch::new()?;
    let env = shell(ROOT, ROOT);
    let own = json!(subject(ROOT, ROOT));
    assert_eq!(s.adds(&env, &[], "impl-zed")?, own);
    assert_eq!(s.adds(&env, &[], "impl-zed")?, own);

    s.json(&s.alpha, &env, &["principal", "retire", "impl-zed"])?;
    let back = s.json(&s.alpha, &env, &["principal", "add", "impl-zed"])?;
    assert_eq!((&back["record"]["subject"], &back["record"]["agent_role"]), (&own, &json!("implementer")), "{back}");
    assert_eq!(s.whoami(&s.alpha, &env)?, (json!("impl-zed"), own));

    s.bind_beside("impl-two", &subject(ROOT, ROOT)).await?;
    let refused = s.refusal(&env, &["principal", "add", "impl-beside-two", "--role", "implementer"])?;
    assert!(refused.contains("2 principals of this project that are not retired are bound to"), "{refused}");
    assert_eq!(s.principals("impl-beside-two")?, Vec::<Value>::new());
    Ok(())
}

/// A thread whose id a principal at work is bound to under another session, as another build of Codex
/// might report it: a bind is refused as the daemon's MCP endpoint refuses the thread's calls, so that it
/// gives the thread no second. Once the first has retired, by the command the refusal prints, the refused
/// command run again binds one, as it says.
#[test]
fn a_thread_bound_under_another_session_is_not_split_in_two() -> Result<()> {
    let s = Scratch::new()?;
    let (before, now) = (shell(ROOT, SPAWNED), shell(OTHER, SPAWNED));
    s.json(&s.alpha, &before, &["principal", "add", "impl-zed", "--role", "implementer"])?;
    s.unbound("impl-old", "implementer")?;
    let bind = ["--as", "impl-old", "principal", "bind", "impl-old"];
    let refused = s.refusal(&now, &bind)?;
    let split = format!(
        "is bound to @impl-zed as {}, under another session than its present one ({OTHER})",
        subject(ROOT, SPAWNED)
    );
    assert!(refused.contains(&split), "{refused}");
    assert_eq!(s.principal("impl-old")?["subject"], Value::Null);

    let again = "and the thread then runs this same command again, which gives it one under this session, its earlier work staying with @impl-zed";
    assert!(refused.contains(again), "{refused}");
    let retired = s.typed(&s.alpha, &[], printed(&refused, "principal retire")?)?;
    assert_eq!(retired.status, Some(0), "{retired:?}");
    assert_eq!(s.json(&s.alpha, &now, &bind)?["subject"], subject(OTHER, SPAWNED));
    Ok(())
}

/// A thread whose id is bound under another session, and that two at work are bound to under its own, is
/// refused a bind for the first: a person settles that one, where the thread itself retires one of the two.
#[tokio::test(flavor = "multi_thread")]
async fn a_bind_is_refused_for_another_session_before_two_at_work() -> Result<()> {
    let s = Scratch::new()?;
    let (before, now) = (subject(ROOT, SPAWNED), subject(OTHER, SPAWNED));
    for (name, bound) in [("impl-zed", &before), ("impl-one", &now), ("impl-two", &now)] {
        s.bind_beside(name, bound).await?;
    }
    s.unbound("impl-old", "implementer")?;
    let refused = s.refusal(&shell(OTHER, SPAWNED), &["--as", "impl-old", "principal", "bind", "impl-old"])?;
    assert!(refused.contains(&format!("is bound to @impl-zed as {before}")), "{refused}");
    Ok(())
}

/// The command a thread bound under another session is refused with names the project the refused one was
/// sent to, and, typed as it is printed where that one was typed, retires the principal there.
#[test]
fn the_retirement_a_split_thread_is_told_names_the_project_the_command_was_sent_to() -> Result<()> {
    let s = Scratch::new()?;
    s.json(&s.alpha, &shell(ROOT, SPAWNED), &["principal", "add", "impl-zed", "--role", "implementer"])?;
    s.unbound("impl-old", "implementer")?;
    let bind = ["--project", "alpha", "--as", "impl-old", "principal", "bind", "impl-old"];
    let refused = s.ended(&s.beta, "json", &shell(OTHER, SPAWNED), &bind)?;
    assert_ne!(refused.status, Some(0), "{refused:?}");
    let retired = s.typed(&s.beta, &[], printed(&refused.err, "principal retire")?)?;
    assert_eq!(retired.status, Some(0), "{refused:?} {retired:?}");
    assert_eq!(s.principal("impl-zed")?["active"], false);
    Ok(())
}

/// A thread's own retired principal does not come back while another at work is bound to the thread's id
/// under another session: two at work would make it two agents, and the daemon's MCP endpoint would
/// refuse it under both. Once the other has retired, it comes back. A command that names it by `--as`
/// brings it back even so, as from any shell.
#[test]
fn a_retired_principal_does_not_come_back_beside_one_of_another_session() -> Result<()> {
    let s = Scratch::new()?;
    let (first, second) = (shell(ROOT, SPAWNED), shell(OTHER, SPAWNED));
    s.json(&s.alpha, &first, &["principal", "add", "impl-zed", "--role", "implementer"])?;
    s.json(&s.alpha, &first, &["principal", "retire", "impl-zed"])?;
    s.unbound("impl-old", "implementer")?;
    s.json(&s.alpha, &second, &["--as", "impl-old", "principal", "bind", "impl-old"])?;

    let come_back = ["principal", "add", "impl-zed"];
    let refused = s.refusal(&first, &come_back)?;
    assert!(refused.contains(&format!("is bound to @impl-old as {}", subject(OTHER, SPAWNED))), "{refused}");
    assert_eq!(s.principal("impl-zed")?["active"], false);
    s.json(&s.alpha, &first, &[&["--as", "impl-zed"][..], &come_back].concat())?;
    assert_eq!(s.principal("impl-zed")?["active"], true);
    s.json(&s.alpha, &[], &["principal", "retire", "impl-zed"])?;

    assert_eq!(s.typed(&s.alpha, &[], printed(&refused, "principal retire")?)?.status, Some(0));
    s.json(&s.alpha, &first, &come_back)?;
    assert_eq!(s.whoami(&s.alpha, &first)?, (json!("impl-zed"), json!(subject(ROOT, SPAWNED))));
    Ok(())
}

/// A thread names itself as another's successor in one step, as any agent does: the successor is bound
/// to it.
#[test]
fn a_thread_names_itself_as_the_successor_of_another() -> Result<()> {
    let s = Scratch::new()?;
    let env = shell(ROOT, ROOT);
    s.unbound("lead-old", "lead")?;
    let made = s.json(&s.alpha, &env, &["principal", "add", "lead-next", "--succeeds", "lead-old"])?;
    assert_eq!(made["record"]["subject"], subject(ROOT, ROOT), "{made}");
    assert_eq!(made["succeeded"]["active"], false, "{made}");
    assert_eq!(s.whoami(&s.alpha, &env)?, (json!("lead-next"), json!(subject(ROOT, ROOT))));
    Ok(())
}

/// A session has one lead, so a thread that names itself as one in a session that has a lead is
/// refused. With the name typed it makes a lead bound to nothing, as from any shell.
#[test]
fn a_thread_does_not_name_itself_a_second_lead_of_its_session() -> Result<()> {
    let s = Scratch::new()?;
    s.json(&s.alpha, &shell(ROOT, ROOT), &["principal", "add", "lead-zed", "--role", "lead"])?;
    let spawned = shell(ROOT, SPAWNED);
    let add = ["principal", "add", "lead-two", "--role", "lead"];
    let refused = s.refusal(&spawned, &add)?;
    assert!(refused.contains(&format!("the session codex:{ROOT} has a lead already, @lead-zed")), "{refused}");
    assert_eq!(s.principals("lead-two")?, Vec::<Value>::new());
    let made = s.json(&s.alpha, &spawned, &[&["--as", "lead-two"][..], &add].concat())?;
    assert_eq!(made["record"]["subject"], Value::Null, "{made}");
    Ok(())
}

/// In a Claude Code session a command runs as if the variables were not there, though a principal is bound
/// to the thread they name, and though they name but half of one.
#[test]
fn a_thread_inside_claude_code_is_not_recognized() -> Result<()> {
    let s = Scratch::new()?;
    s.json(&s.alpha, &shell(ROOT, ROOT), &["principal", "add", "lead-zed", "--role", "lead"])?;
    let inside = [("CLAUDE_CODE_SESSION_ID", "c-1")];
    for args in READS {
        s.same_from(&s.alpha, shell(ROOT, ROOT), &inside, args)?;
    }
    for thread in [&shell(ROOT, ROOT)[..], &[("CODEX_THREAD_ID", ROOT)]] {
        assert_eq!(s.whoami(&s.alpha, &[&inside[..], thread].concat())?, (json!("tester"), Value::Null));
    }
    // What Claude Code sets is the sign of its session, be it an id or not.
    for no_id in [OsStr::new("no id/at all"), OsStr::from_bytes(b"\xff")] {
        let out = s
            .command(&s.alpha, "json", &shell(ROOT, ROOT), &["whoami"])
            .env("CLAUDE_CODE_SESSION_ID", no_id)
            .stdin(Stdio::null())
            .output()?;
        assert!(out.status.success(), "{out:?}");
        let me: Value = serde_json::from_slice(&out.stdout)?;
        assert_eq!((&me["principal"]["handle"], &me["codex_thread"]), (&json!("tester"), &Value::Null), "{no_id:?}");
    }
    Ok(())
}

/// The fwd plugin's stamp, and the JSON of a hook of Claude Code's, say which agent a command is for
/// before the variables of the Codex thread it may have been started from do.
#[test]
fn claude_codes_stamp_and_hooks_come_before_the_thread() -> Result<()> {
    let s = Scratch::new()?;
    let thread = shell(ROOT, ROOT);
    s.json(&s.alpha, &thread, &["principal", "add", "lead-zed", "--role", "lead"])?;
    let stamp = [("FWD_CLAUDE_SESSION", "c-1"), ("FWD_CLAUDE_AGENT", "main")];
    let both = [&stamp[..], &thread].concat();
    s.json(&s.alpha, &both, &["principal", "add", "impl-claude", "--role", "implementer"])?;
    assert_eq!(s.whoami(&s.alpha, &both)?, (json!("impl-claude"), json!("claude-code:c-1/main")));
    let refused = s.refusal(&both, &["--as", "lead-zed", "whoami"])?;
    assert!(refused.contains("an agent acts only as itself"), "{refused}");

    s.json(&s.alpha, &[], &["ask", "Which port?", "--to", "lead-zed"])?;
    let popped = s.claudes_hook("c-2", &thread, &["inbox", "pop", "--hook-event", "PostToolBatch"])?;
    assert_eq!(
        (popped.status, popped.out.as_str()),
        (Some(0), ""),
        "a hook of an agent nobody is bound to: {popped:?}"
    );
    let unread = s.json(&s.alpha, &thread, &["inbox", "--unread"])?;
    assert_eq!(unread.as_array().map(Vec::len), Some(1), "the other agent's hook took none of them: {unread}");
    Ok(())
}

/// The commands that act for the machine or its person are no thread's: the person's bind is not
/// refused as an agent's, and the page is opened as no principal.
#[test]
fn the_persons_commands_are_not_the_threads() -> Result<()> {
    let s = Scratch::new()?;
    let env = shell(ROOT, ROOT);
    s.json(&s.alpha, &env, &["principal", "add", "impl-zed", "--role", "implementer"])?;
    for args in [&["ui", "--no-open"][..], &["project", "list"], &["project", "show"]] {
        s.same_from(&s.alpha, env, &[], args)?;
    }
    s.unbound("lead-old", "lead")?;
    let bound = s.json(&s.alpha, &env, &["admin", "bind", "lead-old", "--subject", &subject(OTHER, OTHER)])?;
    assert_eq!(bound["subject"], subject(OTHER, OTHER), "{bound}");
    Ok(())
}

/// No move of a session's key runs for a thread. The store is one in which the move that a Claude Code
/// agent's command makes would take a principal to the thread's subject: the thread's session has the
/// id of a desktop session, a conversation is recorded for it, and a principal is bound to the same
/// thread's id under that conversation. It stays bound where it is whichever command the thread runs: one
/// that runs for no one, one that is refused, one as the principal bound to it, or one that names the
/// thread or binds it.
#[tokio::test(flavor = "multi_thread")]
async fn a_threads_command_moves_no_principal_to_it() -> Result<()> {
    let s = Scratch::new()?;
    let (app, conversation) = ("local_0d0d0d0d-0d0d-4d0d-8d0d-0d0d0d0d0d0d", "44444444-4444-4444-8444-444444444444");
    let records = s.dir.path().join("home/Library/Application Support/Claude/claude-code-sessions/account/org");
    std::fs::create_dir_all(&records)?;
    let record = json!({"sessionId": app, "cliSessionId": conversation, "title": "a session"});
    std::fs::write(records.join(format!("{app}.json")), record.to_string())?;
    let stamp = [("FWD_CLAUDE_SESSION", conversation), ("FWD_CLAUDE_AGENT", "main"), ("FWD_CLAUDE_APP_SESSION", app)];
    assert_eq!(s.json(&s.alpha, &stamp, &["whoami"])?["session"]["key"], app);

    s.json(&s.alpha, &shell(conversation, SPAWNED), &["principal", "add", "impl-zed", "--role", "implementer"])?;
    let client = s.client().await?;
    let principals = ops::principals(&client.graph).await?;
    let would = session_key::catch_up(&client.graph, &subject(app, SPAWNED), &principals).await?;
    assert!(would.moves(), "the store is one in which the move would take the principal");
    let stays = |after: &str| -> Result<()> {
        assert_eq!(s.principal("impl-zed")?["subject"], subject(conversation, SPAWNED), "{after}");
        Ok(())
    };

    let env = shell(app, SPAWNED);
    assert_eq!(s.whoami(&s.alpha, &env)?, (Value::Null, json!(subject(app, SPAWNED))));
    s.json(&s.alpha, &env, &["task", "list"])?;
    stays("reads of the graph alone")?;
    let add = ["principal", "add", "impl-new", "--role", "implementer"];
    for args in [&["inbox"][..], &["task", "create", "A task"], &add] {
        let refused = s.refusal(&env, args)?;
        assert!(refused.contains("is bound to @impl-zed as"), "{args:?}: {refused}");
    }
    assert_eq!(s.principals("impl-new")?, Vec::<Value>::new());
    stays("commands that are refused")?;
    let context = s.ended(&s.alpha, "text", &env, &["context"])?;
    assert!(context.status == Some(0) && context.out.contains("is bound to @impl-zed as"), "{context:?}");
    stays("a context")?;

    assert_eq!(s.files_as(&shell(conversation, SPAWNED), &[])?, s.principal("impl-zed")?["id"]);
    stays("a command as the principal itself")?;
    for (session, thread, name) in [(app, OTHER, "impl-of-app"), (conversation, ROOT, "impl-of-conversation")] {
        let env = shell(session, thread);
        assert_eq!(s.adds(&env, &[], name)?, subject(session, thread));
        assert_eq!(s.files_as(&env, &[])?, s.principal(name)?["id"]);
        assert_eq!(s.principal(name)?["subject"], subject(session, thread));
    }
    stays("a thread of the session that names itself")?;

    // Retired, it leaves the thread's id free to be bound, and the move would take it still.
    s.json(&s.alpha, &[], &["principal", "retire", "impl-zed"])?;
    let client = s.client().await?;
    let principals = ops::principals(&client.graph).await?;
    assert!(session_key::catch_up(&client.graph, &subject(app, SPAWNED), &principals).await?.moves());
    assert_eq!(s.json(&s.alpha, &env, &["context"])?["state"], "unbound");
    stays("a context once it has retired")?;
    s.unbound("impl-old", "implementer")?;
    let bound = s.json(&s.alpha, &env, &["--as", "impl-old", "principal", "bind", "impl-old"])?;
    assert_eq!(bound["subject"], subject(app, SPAWNED), "{bound}");
    stays("the thread's bind")?;
    assert_eq!(s.files_as(&env, &[])?, s.principal("impl-old")?["id"]);
    stays("a command as the principal bound to the thread")
}

/// Whom a thread's command acts as is found in the project the command runs in: as the thread's
/// principal where one is bound to it, and as no one where none is. Where the directory is no project's it
/// fails as any shell's does, but for `fwd context` (context.rs). A command on a record of another project
/// runs there, whichever directory it is typed in.
#[test]
fn a_thread_bound_in_one_project_is_its_principal_there_alone() -> Result<()> {
    let s = Scratch::new()?;
    let env = shell(ROOT, ROOT);
    s.json(&s.alpha, &env, &["principal", "add", "lead-zed", "--role", "lead"])?;
    assert_eq!(s.whoami(&s.beta, &env)?, (Value::Null, json!(subject(ROOT, ROOT))));
    s.same_from(s.dir.path(), env, &[], &["inbox"])?;
    let there = s.json(&s.beta, &env, &["--project", "alpha", "whoami"])?;
    assert_eq!(there["principal"]["handle"], "lead-zed", "{there}");

    let task = |dir: &Path| -> Result<String> {
        let made = s.json(dir, &[], &["task", "create", "A task"])?;
        Ok(made["record"]["id"].as_str().ok_or_else(|| anyhow!("no id in {made}"))?.to_string())
    };
    let (in_alpha, in_beta) = (task(&s.alpha)?, task(&s.beta)?);
    let author = |dir: &Path, on: &str| -> Result<Value> {
        let made = s.json(dir, &env, &["comment", on, "Noted"])?;
        Ok(made["record"]["author"].clone())
    };
    assert_eq!(author(&s.beta, &in_alpha)?, s.principal("lead-zed")?["id"]);
    let refused = s.refusal(&env, &["comment", &in_beta, "Noted"])?;
    assert!(refused.contains("which has not named itself in this project"), "{refused}");
    let named = printed(&refused, "principal add")?;
    assert!(named.starts_with("fwd --project 'beta' principal add "), "{refused}");
    Ok(())
}
