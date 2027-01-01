//! `fwd context` as an agent gets it back when its context starts over: run by the agent itself,
//! by its session's hook, or by a skill as it loads, which names the session since nothing stamps
//! its command. Each test runs the CLI against a scratch daemon of its own, which hosts two
//! projects, alpha and beta, that the person `tester` made.

use ankurah::property::{Json, Ref};
use ankurah::EntityId;
use ankurah_commons::records::{AcceptanceCriteria, Description, Labels, Priority, Reason, Title};
use anyhow::{anyhow, Result};
use fwd_core::anchoring::git;
use fwd_core::daemon::{self, Autostart, Bind, Client, PortFile};
use fwd_core::model::*;
use fwd_core::naming;
use fwd_core::project::{NamedProject, Paths};
use fwd_core::rules::short_id;
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

/// The Claude Code session the agent here runs in, whose own thread is the agent.
const SESSION: &str = "0b5e55ed-1d1e-4c0a-9d2e-5ca1ab1e0001";

/// A scratch folder holding a daemon's runtime and data folders and a checkout of each of its two
/// projects. The daemon is stopped when the test ends.
struct Scratch {
    dir: tempfile::TempDir,
    alpha: PathBuf,
    beta: PathBuf,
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
        let s = Scratch { dir, alpha, beta };
        s.json(&s.alpha, None, &["init", "--name", "alpha", "--handle", "tester"])?;
        s.json(&s.beta, None, &["init", "--name", "beta", "--handle", "tester"])?;
        Ok(s)
    }

    /// `fwd <args>` in `dir`, reaching this scratch daemon only, with none of the caller's settings
    /// that would choose another project, principal or agent, colour what clap writes or put log
    /// lines on standard error; stamped, as the fwd plugin stamps a command, with the session's
    /// agent `agent` (`main` for its own thread) when one is given.
    fn command(&self, dir: &Path, agent: Option<&str>, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_fwd"));
        command
            .current_dir(dir)
            .env("FWD_RUNTIME_DIR", self.dir.path().join("run"))
            .env("FWD_DATA_DIR", self.dir.path().join("data"))
            .env("FWD_DEV_RUNNER_DIR", self.dir.path().join("dev-runner"))
            .env("NO_COLOR", "1");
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
            "RUST_LOG",
        ] {
            command.env_remove(name);
        }
        if let Some(agent) = agent {
            command.env("FWD_CLAUDE_SESSION", SESSION).env("FWD_CLAUDE_AGENT", agent);
        }
        command.args(args);
        command
    }

    /// What `fwd <args>` prints, which must succeed.
    fn text(&self, dir: &Path, agent: Option<&str>, args: &[&str]) -> Result<String> {
        let out = self.command(dir, agent, args).output()?;
        if !out.status.success() {
            return Err(anyhow!("fwd {} failed: {}", args.join(" "), String::from_utf8_lossy(&out.stderr)));
        }
        Ok(String::from_utf8(out.stdout)?)
    }

    /// What `fwd <args>`, which must succeed, prints and what it says on standard error, in the order
    /// it wrote them, as a terminal shows them: both streams go to one file.
    fn as_a_terminal_shows(&self, dir: &Path, agent: Option<&str>, args: &[&str]) -> Result<String> {
        let path = self.dir.path().join("both.txt");
        let both = std::fs::File::create(&path)?;
        let status = self.command(dir, agent, args).stdout(both.try_clone()?).stderr(both).status()?;
        let shown = std::fs::read_to_string(&path)?;
        if !status.success() {
            return Err(anyhow!("fwd {} failed: {shown}", args.join(" ")));
        }
        Ok(shown)
    }

    /// The JSON `fwd --format json <args>` prints, which must succeed.
    fn json(&self, dir: &Path, agent: Option<&str>, args: &[&str]) -> Result<Value> {
        Ok(serde_json::from_str(&self.text(dir, agent, &[&["--format", "json"][..], args].concat())?)?)
    }

    /// The id of what `fwd <args>`, a command that makes something, made.
    fn made(&self, dir: &Path, agent: Option<&str>, args: &[&str]) -> Result<String> {
        let made = self.json(dir, agent, args)?;
        Ok(made["record"]["id"].as_str().ok_or_else(|| anyhow!("no id under record in {made}"))?.to_string())
    }

    /// A client of the project whose checkout is `dir`, holding its graph, for what the CLI cannot
    /// make: records that share a creation time.
    async fn client(&self, dir: &Path) -> Result<Client> {
        let shown = self.json(dir, None, &["project", "show"])?;
        let project = NamedProject {
            id: shown["id"].as_str().ok_or_else(|| anyhow!("no id in {shown}"))?.parse()?,
            name: shown["name"].as_str().unwrap_or_default().to_string(),
        };
        let paths = Paths { runtime_dir: self.dir.path().join("run"), data_dir: self.dir.path().join("data") };
        daemon::ensure_daemon(&paths, &project, Autostart::Never).await
    }

    /// Returns once the principal the session's agent `agent` is bound to in `dir`'s project holds
    /// `count` unread notifications: `fwd watch` ends as the last of them arrives.
    fn told(&self, dir: &Path, agent: &str, count: usize) -> Result<()> {
        self.text(dir, Some(agent), &["--format", "json", "watch", "--count", &count.to_string(), "--timeout", "60"])
            .map(drop)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = self.command(self.dir.path(), None, &["daemon", "stop"]).output();
    }
}

/// What `fwd context` tells an agent of keeping its lists true, where its tasks, its questions and its
/// memories are all among them.
const UPKEEP: &str = "Keep these lists true as you work, not at the end: `fwd task hold <id> --reason <why>` when you stop working on a task, `fwd task start <id>` when you go on, `fwd task submit <id> --evidence <what shows it>` once it is merged or finished; `fwd message resolve <id>` when a question you asked is answered, `fwd ask` for a new one; `fwd intention unassign <id>` when an intention no longer guides the work; `fwd memory create '<one sentence>' --why <why>` for what the next reader would otherwise have to learn again, `fwd memory touch --for <what it bore on> <id>` for one that shaped what you did, and only for that, `fwd memory detach --reason <why> <id>` when one no longer bears on the work. The person reads them beside your chat as what is current.";

/// What [`UPKEEP`] says of the memories, which it leaves out where they are not included.
const OF_MEMORIES: &str = "; `fwd memory create '<one sentence>' --why <why>` for what the next reader would otherwise have to learn again, `fwd memory touch --for <what it bore on> <id>` for one that shaped what you did, and only for that, `fwd memory detach --reason <why> <id>` when one no longer bears on the work";

/// What alpha holds for the session's own thread, `impl-sam`, once [`one_of_each`] has run.
struct Held {
    asked_of_it: String,
    it_asked: String,
    started: String,
    to_start: String,
    ready: String,
}

/// The session's own thread names itself `impl-sam` in alpha and holds one of each: a task the
/// person assigned to it and it started, and another assigned to it that it has not started, which
/// is ready; a question it asked the person, a question the person asked it, and the unread
/// notifications of the assignments and the question; a task no one holds is ready, its title on
/// two lines. The person's question is written last, so that once it has reached the agent routing
/// has done with all that came before it.
fn one_of_each(s: &Scratch) -> Result<Held> {
    s.json(&s.alpha, Some("main"), &["principal", "add", "impl-sam", "--role", "implementer"])?;
    let started = s.made(&s.alpha, None, &["task", "create", "Retry on disconnect"])?;
    s.json(&s.alpha, None, &["task", "assign", &started, "impl-sam"])?;
    s.json(&s.alpha, Some("main"), &["task", "start", &started])?;
    let to_start = s.made(&s.alpha, None, &["task", "create", "Log each retry"])?;
    s.json(&s.alpha, None, &["task", "assign", &to_start, "impl-sam"])?;
    let ready = s.made(&s.alpha, None, &["task", "create", "Cap the\nbackoff"])?;
    let it_asked = s.made(&s.alpha, Some("main"), &["ask", "--to", "tester", "should the primer name the page?"])?;
    let asked_of_it = s.made(&s.alpha, None, &["ask", "--to", "impl-sam", "does the retry cover the page too?"])?;
    s.told(&s.alpha, "main", 3)?;
    Ok(Held { asked_of_it, it_asked, started, to_start, ready })
}

/// The records of the section `section` of the principal `p` of a JSON answer.
fn records<'a>(p: &'a Value, section: &str) -> Vec<&'a Value> {
    p["sections"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|s| s["section"] == section)
        .flat_map(|s| s["records"].as_array().into_iter().flatten())
        .collect()
}

/// The ids of the records of `section` of the principal `p` of a JSON answer.
fn ids(p: &Value, section: &str) -> Vec<String> {
    records(p, section).iter().filter_map(|r| r["id"].as_str().map(str::to_string)).collect()
}

/// A task titled `title` of which fwd's own component, or a sparse one of its name, says `task`, with
/// each other component a task carries, none of them saying anything.
fn titled<T>(title: String, task: T) -> (T, Title, Description, Reason, AcceptanceCriteria, Priority, Labels) {
    (
        task,
        Title { title },
        Description { description: String::new() },
        Reason { reason: String::new() },
        AcceptanceCriteria { criteria: String::new() },
        Priority { priority: None },
        Labels { labels: Json::new(json!([])) },
    )
}

/// One read covers the agent in every project: bound to `impl-sam` in alpha and to `lead-sam` in
/// beta, the agent's `fwd context` run in alpha lists both, alpha first, each with its project's id
/// and name and its own project's records, and the ready tasks of alpha alone, where it works.
#[test]
fn one_read_covers_each_principal_bound_to_the_agent_in_every_project() -> Result<()> {
    let s = Scratch::new()?;
    s.json(&s.alpha, Some("main"), &["principal", "add", "impl-sam", "--role", "implementer"])?;
    s.json(&s.beta, Some("main"), &["principal", "add", "lead-sam", "--role", "lead"])?;
    let ready_in_alpha = s.made(&s.alpha, None, &["task", "create", "Cap the backoff"])?;
    s.made(&s.beta, None, &["task", "create", "Write the primer"])?;
    let held_in_beta = s.made(&s.beta, None, &["task", "create", "Name the page"])?;
    s.json(&s.beta, None, &["task", "assign", &held_in_beta, "lead-sam"])?;
    s.json(&s.beta, Some("main"), &["task", "start", &held_in_beta])?;

    let printed = s.json(&s.alpha, Some("main"), &["context"])?;
    let principals = printed["principals"].as_array().ok_or_else(|| anyhow!("no principals in {printed}"))?;
    let named: Vec<(&str, &str, &str)> = principals
        .iter()
        .map(|p| {
            (
                p["project"]["name"].as_str().unwrap_or(""),
                p["name"].as_str().unwrap_or(""),
                p["role"].as_str().unwrap_or(""),
            )
        })
        .collect();
    assert_eq!(named, [("alpha", "impl-sam", "implementer"), ("beta", "lead-sam", "lead")], "{printed}");
    for (p, checkout) in principals.iter().zip([&s.alpha, &s.beta]) {
        assert_eq!(p["project"]["id"], s.json(checkout, None, &["project", "show"])?["id"], "{p}");
    }
    assert_eq!(ids(&principals[0], "ready"), [ready_in_alpha], "{printed}");
    assert_eq!(ids(&principals[1], "assigned"), [held_in_beta], "{printed}");
    let beta_sections: Vec<&str> =
        principals[1]["sections"].as_array().into_iter().flatten().filter_map(|s| s["section"].as_str()).collect();
    assert_eq!(
        beta_sections,
        ["asked_of_you", "you_asked", "assigned", "unread"],
        "no ready tasks where it does not work"
    );
    Ok(())
}

/// A skill names the session on the command, since nothing stamps a command it runs as it loads:
/// `--session` reads what the session's own thread holds, whoever runs it, a subagent's stamp
/// included, and writes nothing, and only `fwd context` takes it. A session no principal is bound
/// to gets one line saying how its agent comes to hold work, exit 0, and in JSON a state that says
/// so with the same commands.
#[test]
fn a_session_named_on_the_command_reads_as_its_own_thread_whoever_runs_it_and_writes_nothing() -> Result<()> {
    let s = Scratch::new()?;
    one_of_each(&s)?;
    s.json(&s.alpha, Some("a1"), &["principal", "add", "impl-other", "--role", "implementer"])?;
    let stamped = s.json(&s.alpha, Some("main"), &["context"])?;
    let before =
        (s.json(&s.alpha, None, &["principal", "list", "--all"])?, s.json(&s.alpha, Some("main"), &["inbox"])?);
    assert_eq!(s.json(&s.alpha, None, &["context", "--session", SESSION])?, stamped);
    assert_eq!(s.json(&s.alpha, Some("a1"), &["context", "--session", SESSION])?, stamped, "it wins over a stamp");
    let after = (s.json(&s.alpha, None, &["principal", "list", "--all"])?, s.json(&s.alpha, Some("main"), &["inbox"])?);
    assert_eq!(after, before, "nothing was written: no principal stamped, no notification read");

    for refused in [&["task", "create", "Leak", "--session", SESSION][..], &["inbox", "--session", SESSION]] {
        let out = s.command(&s.alpha, None, refused).output()?;
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success() && said.contains("unexpected argument '--session'"), "{refused:?}: {said}");
    }

    let outside = s.dir.path();
    let nobody = "0b5e55ed-1d1e-4c0a-9d2e-5ca1ab1e0002";
    let line = s.text(outside, None, &["context", "--session", nobody, "--format", "text"])?;
    assert_eq!(
        line,
        format!("fwd: nothing to show: no principal is bound to the Claude Code agent claude-code:{nobody}/main in any project; name yourself with `fwd principal add <name> --role <role>`, or `fwd principal add <name> --succeeds <old name>` when this session carries on another's work\n")
    );
    let state = s.json(outside, None, &["context", "--session", nobody])?;
    assert_eq!(state["state"], "unbound");
    assert_eq!(
        state["fix"],
        "fwd principal add <name> --role <role>, or fwd principal add <name> --succeeds <old name> when this session carries on another's work"
    );
    Ok(())
}

/// The command still runs by the name it had before, `fwd prime`, which hooks, skills and scripts
/// kept outside this repository call: given the same flags it prints on standard output what
/// `fwd context` prints, byte for byte, and ends as it ends, and on standard error it says first,
/// once, that the command is `fwd context` now, and then what `fwd context` says there, for a
/// command refused before its agent is known as for one that answers. The sentence is written before
/// the answer, so that a terminal shows it above. Under its own name the command does not say so,
/// for a session named `prime` either, and `fwd --help` lists `context` among the commands and has
/// the old name nowhere.
#[test]
fn the_old_name_prints_what_context_prints_and_says_that_the_command_is_context_now() -> Result<()> {
    let s = Scratch::new()?;
    one_of_each(&s)?;
    let sentence = "fwd: took `fwd prime` as `fwd context`, the command's name now: the old name is read only until the hooks, skills and scripts that call it have moved, so call `fwd context`".to_string();
    // What a command printed, the lines it said on standard error, and how it ended.
    let ran = |agent: &str, args: &[&str]| -> Result<(String, Vec<String>, Option<i32>)> {
        let out = s.command(&s.alpha, Some(agent), args).output()?;
        let said = String::from_utf8(out.stderr)?.lines().map(str::to_string).collect();
        Ok((String::from_utf8(out.stdout)?, said, out.status.code()))
    };
    // The last row's stamp gives an agent's id that is none, which refuses the command.
    for (agent, flags, answers) in [
        ("main", &["--format", "text"][..], true),
        ("main", &["--format", "hook", "--timeout", "600"], true),
        ("main", &["--format", "json", "--include", "questions,assigned", "--max-chars", "400"], true),
        ("main", &["--format", "text", "--session", SESSION], true),
        ("no/such", &["--format", "text"], false),
    ] {
        let (printed, said, ended) = ran(agent, &[&["context"], flags].concat())?;
        if answers {
            assert!(printed.contains("impl-sam") && ended == Some(0), "{flags:?}: {printed}");
        } else {
            let refused = said.iter().any(|line| line.contains("`no/such` is not a Claude Code agent id"));
            assert!(printed.is_empty() && refused && ended == Some(1), "{printed}{said:?}{ended:?}");
        }
        assert!(!said.contains(&sentence), "{flags:?}: {said:?}");
        let by_old_name = ran(agent, &[&["prime"], flags].concat())?;
        let said_by_old_name = [vec![sentence.clone()], said].concat();
        assert_eq!(by_old_name, (printed, said_by_old_name, ended), "{flags:?}");
    }
    let answer = s.text(&s.alpha, Some("main"), &["context", "--format", "text"])?;
    let shown = s.as_a_terminal_shows(&s.alpha, Some("main"), &["prime", "--format", "text"])?;
    assert_eq!(shown, format!("{sentence}\n{answer}"));

    let (printed, said, ended) = ran("main", &["context", "--session", "prime", "--format", "text"])?;
    assert_eq!(ended, Some(0), "{said:?}");
    assert!(printed.contains("claude-code:prime/main") && !said.contains(&sentence), "{printed}{said:?}");

    let help = s.text(s.dir.path(), None, &["--help"])?;
    let commands: Vec<&str> = help
        .lines()
        .skip_while(|line| *line != "Commands:")
        .skip(1)
        .take_while(|line| !line.is_empty())
        .filter_map(|line| line.split_whitespace().next())
        .collect();
    assert!(commands.contains(&"context") && !help.contains("prime"), "{help}");
    Ok(())
}

/// A command line the grammar refuses is never answered with the name the command had before: not
/// among the commands near a mistyped one, which are offered without it, or not at all where it is
/// the only one; not among the commands listed to a command line that names none, whether an
/// option or the environment gave it something to act on, nor in the help a bare `fwd` is answered
/// with; and not by advice to take away the `--` before it. The refusal is said on standard error,
/// before anything runs.
#[test]
fn a_refused_command_line_is_never_answered_with_the_old_name() -> Result<()> {
    let none_named = "'fwd' requires a subcommand but one was not provided";
    // Were one of these command lines taken, it would run on these folders and no one's own.
    let dir = tempfile::tempdir()?;
    for (typed, acts_as, refusal, offered) in [
        (&["prim"][..], None, "unrecognized subcommand 'prim'", None),
        (&["time"], None, "unrecognized subcommand 'time'", None),
        (&["princ"], None, "unrecognized subcommand 'princ'", Some("'principal'")),
        (&["price"], None, "unrecognized subcommand 'price'", Some("'project', 'principal'")),
        (&["--format", "json"], None, none_named, Some(", context, graph, ")),
        (&[], Some("alice"), none_named, Some(", context, graph, ")),
        (&[], None, "Usage: fwd [OPTIONS] <COMMAND>", Some("\n  context ")),
        (&["--", "prime"], None, "unexpected argument 'prime' found", None),
    ] {
        // Nothing of the caller's environment reaches it: no colour, and no option it did not type.
        let mut command = Command::new(env!("CARGO_BIN_EXE_fwd"));
        command
            .args(typed)
            .env_clear()
            .env("FWD_RUNTIME_DIR", dir.path().join("run"))
            .env("FWD_DATA_DIR", dir.path().join("data"))
            .env("FWD_DEV_RUNNER_DIR", dir.path().join("dev-runner"))
            .envs(acts_as.map(|name| ("FWD_AS", name)));
        let out = command.output()?;
        let said = String::from_utf8(out.stderr)?;
        assert_eq!((out.status.code(), out.stdout.len()), (Some(2), 0), "{typed:?}: {said}");
        assert!(said.contains(refusal), "{typed:?}: {said}");
        assert!(!said.replace(refusal, "").contains("prime"), "{typed:?}: {said}");
        match offered {
            Some(others) => assert!(said.contains(others), "{typed:?}: {said}"),
            None => assert!(!said.contains("tip:"), "{typed:?}: {said}"),
        }
    }
    Ok(())
}

/// What the agent holds comes first, most important first, one line per record by its short id:
/// the question asked of it, the one it asked, its active tasks, which is the one it started, with
/// the one it is to start counted as its backlog, its unread notifications, then the ready task it
/// could start, whose title on two lines is printed on one; the task assigned to it is not listed
/// as ready. After the lists it is told to keep them true as it works, and how to go on.
#[test]
fn what_the_agent_holds_is_listed_most_important_first_one_line_each() -> Result<()> {
    let s = Scratch::new()?;
    let held = one_of_each(&s)?;
    let unread = s.json(&s.alpha, Some("main"), &["inbox", "--unread"])?;
    let notified: Vec<&str> = unread.as_array().into_iter().flatten().filter_map(|n| n["id"].as_str()).collect();
    assert_eq!(notified.len(), 3, "{unread}");
    let short = |id: &str| -> Result<String> { Ok(short_id(&id.parse::<EntityId>()?)) };

    let printed = s.text(&s.alpha, Some("main"), &["context", "--format", "hook"])?;
    let lines: Vec<&str> = printed.lines().collect();
    let held_and_asked = [
        "fwdcentaur context for impl-sam (implementer) in alpha.".to_string(),
        "Questions asked of you (1):".into(),
        format!("{} from @tester: does the retry cover the page too?", short(&held.asked_of_it)?),
        "Questions you asked (1):".into(),
        format!("{} to @tester: should the primer name the page?", short(&held.it_asked)?),
        "Active tasks (1):".into(),
        format!("{} Retry on disconnect [in_progress]", short(&held.started)?),
        "Backlog: 1".into(),
        "Unread notifications (3):".into(),
    ];
    assert_eq!(lines[..9], held_and_asked, "{printed}");
    // The notifications' lines are the inbox's sentences, in the inbox's order.
    for (line, id) in lines[9..12].iter().zip(&notified) {
        assert!(line.starts_with(&format!("{} ", short(id)?)), "{printed}");
    }
    assert_eq!(
        lines[12..],
        [
            "Ready to start (1):".to_string(),
            format!("{} Cap the backoff", short(&held.ready)?),
            UPKEEP.into(),
            "Use `fwd task next --claim` to take work, `fwd inbox pop` to read notifications.".into(),
        ],
        "{printed}"
    );

    let scope = s.made(&s.alpha, None, &["scope", "create", "Replication", "--intention", "Rejoin fast"])?;
    let named = format!("--scope={scope}");
    let in_scope = s.text(&s.alpha, Some("main"), &[&named, "context", "--format", "hook"])?;
    let first = in_scope.lines().next();
    assert_eq!(first, Some("fwdcentaur context for impl-sam (implementer) in alpha, in the scope Replication."));
    Ok(())
}

/// `fwd context` lists as active the tasks the agent works on now and counts the others (D287,
/// "Active Tasks lists only what is being worked on now; what is next up for the session is its
/// backlog, shown as a count"; D281, "A task on hold has the status on hold: it is in progress
/// nowhere"):
/// the task it started is listed, the one it is to start is counted as its backlog, and one on
/// hold as on hold, in the text and in the JSON, a count of none left out of the text. Started, a
/// task leaves the backlog, or on hold, for the list.
#[test]
fn the_backlog_and_the_tasks_on_hold_are_counted_and_not_listed_among_the_active_tasks() -> Result<()> {
    let s = Scratch::new()?;
    let held = one_of_each(&s)?;
    let short = |id: &str| -> Result<String> { Ok(short_id(&id.parse::<EntityId>()?)) };
    let started = format!("{} Retry on disconnect [in_progress]", short(&held.started)?);
    // The lines after the one saying who the agent is, and the section of its tasks in the JSON:
    // the ids it lists, then how many it counts as listed, in the backlog and on hold.
    let tasks = || -> Result<(Vec<String>, Vec<String>, [Value; 3])> {
        let text = s.text(&s.alpha, Some("main"), &["context", "--format", "text", "--include", "assigned"])?;
        let json = s.json(&s.alpha, Some("main"), &["context", "--include", "assigned"])?;
        let principal = &json["principals"][0];
        let section = &principal["sections"][0];
        assert_eq!((&section["section"], &section["shown"]), (&json!("assigned"), &section["of"]), "{principal}");
        let counts = [section["of"].clone(), section["backlog"].clone(), section["on_hold"].clone()];
        Ok((text.lines().skip(1).map(str::to_string).collect(), ids(principal, "assigned"), counts))
    };
    let told = UPKEEP
        .replace("; `fwd message resolve <id>` when a question you asked is answered, `fwd ask` for a new one", "")
        .replace(OF_MEMORIES, "");

    let (lines, listed, counts) = tasks()?;
    assert_eq!(lines, ["Active tasks (1):", started.as_str(), "Backlog: 1", told.as_str()]);
    assert_eq!((listed, counts), (vec![held.started.clone()], [json!(1), json!(1), json!(0)]));

    let reason = "waits for the merge of pull request 12";
    s.json(&s.alpha, Some("main"), &["task", "hold", &held.started, "--reason", reason])?;
    let (lines, listed, counts) = tasks()?;
    assert_eq!(lines, ["Backlog: 1", "On hold: 1", told.as_str()], "no heading over no active task");
    assert_eq!((listed, counts), (Vec::new(), [json!(0), json!(1), json!(1)]));

    for task in [&held.started, &held.to_start] {
        s.json(&s.alpha, Some("main"), &["task", "start", task])?;
    }
    let (lines, listed, counts) = tasks()?;
    let now_started = format!("{} Log each retry [in_progress]", short(&held.to_start)?);
    assert_eq!(lines, ["Active tasks (2):", started.as_str(), now_started.as_str(), told.as_str()]);
    assert_eq!((listed, counts), (vec![held.started.clone(), held.to_start.clone()], [json!(2), json!(0), json!(0)]));
    Ok(())
}

/// The text is the same byte for byte while what it shows is unchanged, so that a caller keeping
/// it where any change costs, a system prompt, pays once: two runs print the same, ready tasks and
/// notifications that share their time listed by id; and the sections that change only with what
/// the agent holds (`--include questions,assigned`) leave out the others, with the line on how to
/// go on, and print the same after a task is filed that changes the whole text.
#[tokio::test]
async fn the_text_is_the_same_byte_for_byte_while_what_it_shows_is_unchanged() -> Result<()> {
    let s = Scratch::new()?;
    one_of_each(&s)?;
    let client = s.client(&s.alpha).await?;
    let graph = &client.graph;
    let tester = naming::principal_named(graph, "tester", None).await?.ok_or_else(|| anyhow!("no tester"))?.id();
    let agent = naming::principal_named(graph, "impl-sam", None).await?.ok_or_else(|| anyhow!("no impl-sam"))?.id();
    let at = 1_790_000_000_000;
    let trx = graph.begin();
    let (mut tied_tasks, mut tied_notes) = (Vec::new(), Vec::new());
    for n in 0..6 {
        let task = Task {
            project: graph.project(),
            status: TaskStatus::Open,
            needs_review: false,
            not_before: None,
            assignee: None,
            context: Json::new(json!({})),
            created_by: Ref::new(tester),
            created: at,
            updated: at,
            closed: None,
            closed_reason: None,
        };
        tied_tasks.push(trx.create(&titled(format!("Tied task {n}"), task)).await?.0.id());
        let note = Notification {
            project: graph.project(),
            recipient: Ref::new(agent),
            notification_type: NotificationType::TaskProposed,
            status: NotificationStatus::Unread,
            priority: MessagePriority::Later,
            created: at,
            updated: None,
            target: Json::new(json!({"type": "Task", "id": tied_tasks[n].to_base64()})),
            originator: Json::new(json!({})),
        };
        tied_notes.push(trx.create(&note).await?.id());
    }
    trx.commit().await?;
    drop(client);

    let whole = || s.text(&s.alpha, Some("main"), &["context", "--format", "text"]);
    let first = whole()?;
    assert_eq!(whole()?, first);
    let listed: Vec<String> = first.lines().filter_map(|line| line.split(' ').next()).map(str::to_string).collect();
    for tied in [&mut tied_tasks, &mut tied_notes] {
        tied.sort();
        let shorts: Vec<String> = tied.iter().map(short_id).collect();
        let order: Vec<&String> = listed.iter().filter(|word| shorts.contains(word)).collect();
        assert_eq!(order, shorts.iter().collect::<Vec<_>>(), "listed by id: {first}");
    }

    let held = || s.text(&s.alpha, Some("main"), &["context", "--format", "text", "--include", "questions,assigned"]);
    let held_before = held()?;
    for left_out in ["Unread notifications", "Ready to start", "Use `fwd"] {
        assert!(!held_before.contains(left_out), "{held_before}");
    }
    s.made(&s.alpha, None, &["task", "create", "Write the primer"])?;
    assert_ne!(whole()?, first, "a task filed changes the ready tasks");
    assert_eq!(held()?, held_before);
    Ok(())
}

/// The JSON holds what the text lists: each section with its records in the text's order, each
/// record with its whole id, its kind, its line's text and its path on the page, the address the
/// panel adds it to given once.
#[test]
fn the_json_holds_the_records_the_text_lists() -> Result<()> {
    let s = Scratch::new()?;
    one_of_each(&s)?;
    let text = s.text(&s.alpha, Some("main"), &["context", "--format", "text"])?;
    let json = s.json(&s.alpha, Some("main"), &["context"])?;
    let principal = &json["principals"][0];
    let alpha: uuid::Uuid = principal["project"]["id"].as_str().unwrap_or_default().parse()?;
    let mut as_lines = Vec::new();
    for section in principal["sections"].as_array().into_iter().flatten() {
        for r in section["records"].as_array().into_iter().flatten() {
            let id: EntityId = r["id"].as_str().unwrap_or_default().parse()?;
            as_lines.push(format!("{} {}", short_id(&id), r["title"].as_str().unwrap_or("")));
            let route = match r["kind"].as_str() {
                Some("task") => Some(format!("?p={alpha}#/tasks/{}", id.to_base64())),
                Some("ask") => Some(format!("?p={alpha}#/questions/{}", id.to_base64())),
                _ => None,
            };
            assert_eq!(r["path"], json!(route), "{r}");
        }
    }
    // Less the headings, the count of the backlog, and what the agent is told.
    let text_lines: Vec<&str> = text
        .lines()
        .filter(|line| {
            !line.ends_with(':')
                && !["fwdcentaur ", "Backlog: ", "Keep ", "Use "].iter().any(|said| line.starts_with(said))
        })
        .collect();
    assert_eq!(as_lines, text_lines, "{json}\n{text}");
    let sections: Vec<(&str, u64, u64)> = principal["sections"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| (s["section"].as_str().unwrap_or(""), s["shown"].as_u64().unwrap_or(9), s["of"].as_u64().unwrap_or(9)))
        .collect();
    assert_eq!(
        sections,
        [("asked_of_you", 1, 1), ("you_asked", 1, 1), ("assigned", 1, 1), ("unread", 3, 3), ("ready", 1, 1)]
    );
    assert!(json["page"].as_str().is_some_and(|page| page.starts_with("http://127.0.0.1:")), "{json}");
    Ok(())
}

/// Work moved to another project is still the agent's: a task it started and the questions
/// about it, one asked of it and one it asked, moved from alpha to beta, are listed under its
/// principal of alpha, each naming beta on its line and in the JSON, which gives each a path there,
/// as it gives the task that stayed one in alpha.
#[test]
fn work_moved_to_another_project_is_still_held_and_names_where_it_is() -> Result<()> {
    let s = Scratch::new()?;
    s.json(&s.alpha, Some("main"), &["principal", "add", "impl-sam", "--role", "implementer"])?;
    let stayed = s.made(&s.alpha, None, &["task", "create", "Cap the backoff"])?;
    let task = s.made(&s.alpha, None, &["task", "create", "Retry on disconnect"])?;
    for started in [&stayed, &task] {
        s.json(&s.alpha, Some("main"), &["task", "start", started])?;
    }
    let it_asked = s.made(&s.alpha, Some("main"), &["ask", "--to", "tester", "--about", &task, "which backoff?"])?;
    let asked_of_it = s.made(&s.alpha, None, &["ask", "--to", "impl-sam", "--about", &task, "how long a wait?"])?;
    s.json(&s.alpha, None, &["task", "move", "--to", "beta", &task])?;

    let json = s.json(&s.alpha, Some("main"), &["context"])?;
    let principal = &json["principals"][0];
    assert_eq!(principal["project"]["name"], "alpha", "{json}");
    let project_id = |dir: &Path| -> Result<String> {
        Ok(s.json(dir, None, &["project", "show"])?["id"].as_str().unwrap_or_default().to_string())
    };
    let (alpha, beta) = (project_id(&s.alpha)?, project_id(&s.beta)?);
    for (section, id, path) in [
        ("asked_of_you", &asked_of_it, format!("?p={beta}#/questions/{asked_of_it}")),
        ("you_asked", &it_asked, format!("?p={beta}#/questions/{it_asked}")),
    ] {
        let listed = records(principal, section);
        assert_eq!(listed.len(), 1, "{section}: {json}");
        assert_eq!(listed[0]["id"], *id);
        assert_eq!(listed[0]["project"]["name"], "beta", "{section}: {json}");
        assert_eq!(listed[0]["path"], path);
    }
    let assigned = records(principal, "assigned");
    let paths: Vec<(&Value, &Value, &Value)> = assigned.iter().map(|r| (&r["id"], &r["project"], &r["path"])).collect();
    let (moved, kept) = (json!(format!("?p={beta}#/tasks/{task}")), json!(format!("?p={alpha}#/tasks/{stayed}")));
    let beta_named = json!({"id": beta, "name": "beta"});
    assert_eq!(paths, [(&json!(stayed), &Value::Null, &kept), (&json!(task), &beta_named, &moved)], "{json}");
    let text = s.text(&s.alpha, Some("main"), &["context", "--format", "text"])?;
    let line = format!("{} Retry on disconnect [in_progress] in beta", short_id(&task.parse()?));
    assert!(text.lines().any(|l| l == line), "{text}");
    Ok(())
}

/// The hook of a session's own thread reads for the principal FWD_AS names only while no principal
/// of the project is bound to the thread: once the one bound to it has retired, it prints nothing,
/// as every other hook of a retired principal does, and not the context of the one FWD_AS names.
#[test]
fn a_retired_own_thread_gets_no_one_elses_context_from_fwd_as() -> Result<()> {
    let s = Scratch::new()?;
    s.json(&s.alpha, Some("main"), &["principal", "add", "lead-sam", "--role", "lead"])?;
    s.json(&s.alpha, Some("main"), &["principal", "retire", "lead-sam"])?;
    let mut hook = s.command(&s.alpha, None, &["context", "--format", "hook"]);
    let mut child = hook.env("FWD_AS", "tester").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
    let input = json!({"session_id": SESSION, "hook_event_name": "SessionStart"}).to_string();
    child.stdin.take().ok_or_else(|| anyhow!("no stdin"))?.write_all(input.as_bytes())?;
    let out = child.wait_with_output()?;
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8(out.stdout)?, "");
    Ok(())
}

/// `child`'s output, once it exits within `limit`; an error, the child killed, when it does not,
/// so that a deadline that fails to hold fails the test rather than hanging it.
fn exited_within(mut child: Child, limit: Duration) -> Result<(Output, Duration)> {
    let began = Instant::now();
    let pid = child.id();
    let (done, exited) = std::sync::mpsc::channel();
    let stdout = child.stdout.take();
    std::thread::spawn(move || {
        let mut printed = Vec::new();
        if let Some(mut out) = stdout {
            let _ = std::io::Read::read_to_end(&mut out, &mut printed);
        }
        let _ = done.send((child.wait_with_output(), printed));
    });
    match exited.recv_timeout(limit) {
        Ok((out, printed)) => Ok((Output { stdout: printed, ..out? }, began.elapsed())),
        Err(_) => {
            let _ = Command::new("kill").args(["-9", &pid.to_string()]).status();
            Err(anyhow!("fwd context had not exited {}s after it began", limit.as_secs()))
        }
    }
}

/// Given `--timeout`, nothing outlasts the deadline: a daemon that holds its lock and whose port
/// takes requests and never answers, as the person's machine once had, and a hook's standard input
/// that never closes, end the command by the deadline with exit 0 and one line saying why there
/// is nothing to show, as JSON with `--format json`; with no daemon and none to start, at once,
/// naming that; and a reader of its output gone by then costs it no failure.
#[test]
fn with_a_deadline_nothing_outlasts_it_and_a_reader_gone_costs_no_failure() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let paths = Paths { runtime_dir: dir.path().join("run"), data_dir: dir.path().join("data") };
    std::fs::create_dir_all(&paths.runtime_dir)?;
    let fwd = |args: &[&str]| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_fwd"));
        command
            .current_dir(dir.path())
            .env("FWD_RUNTIME_DIR", &paths.runtime_dir)
            .env("FWD_DATA_DIR", &paths.data_dir)
            .env("FWD_DEV_RUNNER_DIR", dir.path().join("dev-runner"))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .args(args);
        for name in [
            "FWD_PROJECT",
            "FWD_AS",
            "FWD_SCOPE",
            "FWD_DAEMON_BIN",
            "FWD_CLAUDE_SESSION",
            "FWD_CLAUDE_AGENT",
            "FWD_CLAUDE_APP_SESSION",
            "CLAUDE_CODE_HOST_SESSION_ID",
        ] {
            command.env_remove(name);
        }
        command
    };
    // Without the deadline a command waits ten seconds for a daemon to answer, then fails.
    let limit = Duration::from_secs(20);

    let (out, _) = exited_within(
        fwd(&["--no-autostart", "context", "--session", SESSION, "--timeout", "5", "--format", "text"]).spawn()?,
        limit,
    )?;
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(String::from_utf8(out.stdout)?, "fwd: nothing to show: no daemon is running and autostart is off\n");

    let silent = std::net::TcpListener::bind("127.0.0.1:0")?;
    let held = daemon::try_lock(&paths.lifetime_lock())?.ok_or_else(|| anyhow!("the lifetime lock is taken"))?;
    let pf = PortFile {
        port: silent.local_addr()?.port(),
        pid: std::process::id(),
        instance_id: "silent".into(),
        started: 0,
        bind: Bind::Loopback,
    };
    daemon::write_port_file(&paths.port_file(), &pf)?;
    for (format, said) in [
        ("text", "fwd: nothing to show: it did not finish within 2s\n".to_string()),
        ("json", format!("{}\n", json!({"state": "unavailable", "reason": "it did not finish within 2s"}))),
    ] {
        let (out, took) = exited_within(
            fwd(&["context", "--session", SESSION, "--timeout", "2", "--format", format]).spawn()?,
            limit,
        )?;
        assert_eq!(out.status.code(), Some(0), "{format}");
        assert_eq!(String::from_utf8(out.stdout)?, said);
        assert!(took < Duration::from_secs(6), "{format}: it ended {took:?} after it began");
    }
    drop(held);

    // A hook's command reads its standard input before anything else, and here it never closes.
    let mut waiting = fwd(&["context", "--format", "hook", "--timeout", "1"]).stdin(Stdio::piped()).spawn()?;
    let open = waiting.stdin.take();
    let (out, took) = exited_within(waiting, limit)?;
    assert_eq!(
        (out.status.code(), String::from_utf8(out.stdout)?.as_str()),
        (Some(0), "fwd: nothing to show: it did not finish within 1s\n")
    );
    assert!(took < Duration::from_secs(5), "it ended {took:?} after it began");
    // And its reader is gone by the time it says so.
    let mut unread = fwd(&["context", "--format", "hook", "--timeout", "1"]).stdin(Stdio::piped()).spawn()?;
    let still_open = unread.stdin.take();
    drop(unread.stdout.take());
    let (out, _) = exited_within(unread, limit)?;
    assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
    drop((open, still_open));
    Ok(())
}

/// The deadline does not wait for an answer being written: with its reader not reading, an answer
/// longer than the pipe holds stops the command's write, and the deadline ends it all the same,
/// with exit 0.
#[tokio::test]
async fn the_deadline_ends_the_command_while_its_answer_waits_to_be_read() -> Result<()> {
    let s = Scratch::new()?;
    s.json(&s.alpha, Some("main"), &["principal", "add", "impl-sam", "--role", "implementer"])?;
    let client = s.client(&s.alpha).await?;
    let graph = &client.graph;
    let named = |handle: &'static str| async move {
        naming::principal_named(graph, handle, None).await?.map(|p| p.id()).ok_or_else(|| anyhow!("no {handle}"))
    };
    let (tester, agent) = (named("tester").await?, named("impl-sam").await?);
    let trx = graph.begin();
    for n in 0..300 {
        let task = Task {
            project: graph.project(),
            status: TaskStatus::InProgress,
            needs_review: false,
            not_before: None,
            assignee: Some(Ref::new(agent)),
            context: Json::new(json!({})),
            created_by: Ref::new(tester),
            created: n,
            updated: n,
            closed: None,
            closed_reason: None,
        };
        trx.create(&titled(format!("Held task {n} {}", "with a long title ".repeat(16)), task)).await?;
    }
    trx.commit().await?;
    drop(client);

    let mut command = s.command(&s.alpha, Some("main"), &["context", "--format", "text", "--timeout", "3"]);
    let mut child = command.stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
    let never_read = child.stdout.take();
    let (out, _) = exited_within(child, Duration::from_secs(30))?;
    assert_eq!(out.status.code(), Some(0));
    drop(never_read);
    Ok(())
}

/// Given `--timeout`, a standard error with no reader left fails nothing: neither the lead's
/// guidance said beside the answer nor, by the name the command had before, the sentence said ahead
/// of it can be written, and the command prints its answer and exits 0 under either name.
#[test]
fn with_a_deadline_a_standard_error_gone_fails_nothing() -> Result<()> {
    let s = Scratch::new()?;
    s.json(&s.alpha, None, &["--as", "lead-x", "principal", "add", "lead-x", "--role", "lead"])?;
    let printed = |name: &str| -> Result<String> {
        // The reader is gone before the command starts, so that the first line it says finds none.
        let (reader, unread) = std::io::pipe()?;
        drop(reader);
        let mut command = s.command(&s.alpha, None, &["--as", "lead-x", name, "--format", "text", "--timeout", "20"]);
        let child = command.stdout(Stdio::piped()).stderr(unread).spawn()?;
        let (out, _) = exited_within(child, Duration::from_secs(30))?;
        assert_eq!(out.status.code(), Some(0), "{name}");
        Ok(String::from_utf8(out.stdout)?)
    };
    let by_its_name = printed("context")?;
    assert!(by_its_name.starts_with("fwdcentaur context for lead-x (lead) in alpha."), "{by_its_name}");
    assert_eq!(printed("prime")?, by_its_name);
    Ok(())
}

/// A question asked of the agent by its name is found whatever characters the name holds, and
/// whether its addressee is written with the at-sign or without, as routing reads it.
#[tokio::test]
async fn a_question_asked_by_name_is_found_however_the_name_is_written() -> Result<()> {
    let s = Scratch::new()?;
    s.json(&s.alpha, Some("main"), &["principal", "add", "impl-sam", "--role", "implementer"])?;
    let name = r"sam o'brien\x";
    s.json(&s.alpha, Some("main"), &["principal", "rename", name])?;
    let client = s.client(&s.alpha).await?;
    let graph = &client.graph;
    let tester = naming::principal_named(graph, "tester", None).await?.ok_or_else(|| anyhow!("no tester"))?.id();
    let mut asked = Vec::new();
    for (to, text) in [(name.to_string(), "is the retry done?"), (format!("@{name}"), "and the backoff?")] {
        let by_name = fwd_core::ops::MessageContext { to: Some(to), ..Default::default() };
        asked.push(fwd_core::ops::post_message(graph, tester, text, MessagePriority::Now, by_name).await?.to_base64());
    }
    drop(client);
    let json = s.json(&s.alpha, Some("main"), &["context"])?;
    let mut found = ids(&json["principals"][0], "asked_of_you");
    found.sort();
    asked.sort();
    assert_eq!(found, asked, "{json}");
    Ok(())
}

/// A question two of the reads find, asked by the id that is also the agent's name, is listed once.
#[test]
fn a_question_found_two_ways_is_listed_once() -> Result<()> {
    let s = Scratch::new()?;
    s.json(&s.alpha, Some("main"), &["principal", "add", "impl-sam", "--role", "implementer"])?;
    let id = s.json(&s.alpha, Some("main"), &["whoami"])?["principal"]["id"].as_str().unwrap_or_default().to_string();
    // An id may begin with a hyphen, and is no flag where it is written so.
    s.json(&s.alpha, Some("main"), &["principal", "rename", "--", &id])?;
    let question = s.made(&s.alpha, None, &["ask", &format!("--to={id}"), "does the retry hold?"])?;
    let json = s.json(&s.alpha, Some("main"), &["context"])?;
    let principal = &json["principals"][0];
    assert_eq!(ids(principal, "asked_of_you"), [question], "{json}");
    assert_eq!(principal["sections"][0]["of"], 1, "{json}");
    Ok(())
}

/// A project named on the command is read even where the directory alone finds several, which
/// only costs the commands the text names a `--project` each.
#[test]
fn a_project_named_on_the_command_is_read_where_the_directory_finds_several() -> Result<()> {
    let s = Scratch::new()?;
    s.json(&s.beta, Some("main"), &["principal", "add", "lead-sam", "--role", "lead"])?;
    // Alpha's checkout joins beta too, and its marker goes: both projects claim its repository.
    s.json(&s.alpha, None, &["init", "--project", "beta"])?;
    std::fs::remove_file(s.alpha.join(".fwd/project.toml"))?;
    let alone = s.command(&s.alpha, None, &["--format", "json", "task", "list"]).output()?;
    assert!(!alone.status.success(), "the directory alone finds no one project");
    let json = s.json(&s.alpha, Some("main"), &["--project", "beta", "context"])?;
    assert_eq!(json["principals"][0]["name"], "lead-sam", "{json}");
    Ok(())
}

/// The command the last line names for the active tasks a budget left out reads the same working set:
/// it carries the `--project` and the `--as` the caller typed. So does the one that the short line on
/// keeping the lists true names, which prints the standing directions whole.
#[test]
fn the_command_that_prints_the_rest_reads_the_same_working_set() -> Result<()> {
    let s = Scratch::new()?;
    s.json(&s.beta, None, &["--as", "lead-b", "principal", "add", "lead-b", "--role", "lead"])?;
    for title in ["Name the page", "Draw the panel", "Link the records"] {
        let task = s.made(&s.beta, None, &["task", "create", title])?;
        s.json(&s.beta, None, &["--as", "lead-b", "task", "start", &task])?;
    }
    let text = s.text(
        &s.alpha,
        None,
        &["--project", "beta", "--as", "lead-b", "context", "--format", "text", "--max-chars", "200"],
    )?;
    let last = text.lines().last().unwrap_or_default();
    assert!(
        last.contains(": `fwd --project 'beta' --as 'lead-b' context --format text` prints every active task"),
        "{text}"
    );
    let short = "Keep these lists true as you work, not at the end: `fwd --project 'beta' --as 'lead-b' context --format text` says how.";
    assert!(text.lines().any(|line| line == short), "{text}");
    let whole = s.text(&s.alpha, None, &["--project", "beta", "--as", "lead-b", "context", "--format", "text"])?;
    assert!(whole.lines().any(|line| line == UPKEEP), "{whole}");
    Ok(())
}

/// Records that leave fields out, as components of the same names and fewer properties make them.
mod sparse {
    use ankurah::property::{Json, Ref};
    use ankurah::{Component, EntityId};
    use fwd_core::model::{
        MessagePriority, NotificationStatus, NotificationType, Principal, Project, RelationKind, RelationStatus,
        TaskStatus,
    };
    use serde::{Deserialize, Serialize};

    /// A relation with no creation time.
    #[derive(Component, Debug, Clone, Serialize, Deserialize)]
    #[component(no_ffi)]
    pub struct Relation {
        pub project: Ref<Project>,
        #[active_type(LWW)]
        pub kind: RelationKind,
        pub from_id: EntityId,
        pub to_id: EntityId,
        #[active_type(LWW)]
        pub status: RelationStatus,
        pub created_by: Ref<Principal>,
        pub via: Json,
    }

    /// What fwd's own component says of a task with no creation time.
    #[derive(Component, Debug, Clone, Serialize, Deserialize)]
    #[component(no_ffi)]
    pub struct Task {
        pub project: Ref<Project>,
        #[active_type(LWW)]
        pub status: TaskStatus,
        pub assignee: Option<Ref<Principal>>,
        pub needs_review: bool,
        #[active_type(LWW)]
        pub not_before: Option<i64>,
        pub context: Json,
        pub created_by: Ref<Principal>,
    }

    /// A notification with no creation time.
    #[derive(Component, Debug, Clone, Serialize, Deserialize)]
    #[component(no_ffi)]
    pub struct Notification {
        pub project: Ref<Project>,
        pub recipient: Ref<Principal>,
        #[active_type(LWW)]
        pub notification_type: NotificationType,
        #[active_type(LWW)]
        pub status: NotificationStatus,
        #[active_type(LWW)]
        pub priority: MessagePriority,
        pub target: Json,
        pub originator: Json,
    }
}

/// `fwd context` prints a record that leaves a field out: a question with no text is one line that
/// ends at its colon, a ready task with no creation time is listed by its title, and a notification
/// with no creation time by its sentence, none of them failing the read or left out as unreadable
/// for a fact only the person's view shows.
#[tokio::test]
async fn a_record_that_leaves_a_field_out_is_printed() -> Result<()> {
    let s = Scratch::new()?;
    s.json(&s.alpha, Some("main"), &["principal", "add", "impl-sam", "--role", "implementer"])?;
    let client = s.client(&s.alpha).await?;
    let graph = &client.graph;
    let named = |handle: &'static str| async move {
        naming::principal_named(graph, handle, None).await?.map(|p| p.id()).ok_or_else(|| anyhow!("no {handle}"))
    };
    let (tester, agent) = (named("tester").await?, named("impl-sam").await?);
    let to_agent = fwd_core::ops::MessageContext { to: Some(agent.to_base64()), ..Default::default() };
    let empty = fwd_core::ops::post_message(graph, tester, "", MessagePriority::Now, to_agent).await?;
    let ctx = client.node.context_async(ankurah::policy::DEFAULT_CONTEXT).await?;
    let trx = ctx.begin();
    let undated = sparse::Task {
        project: graph.project(),
        status: TaskStatus::Open,
        assignee: None,
        needs_review: false,
        not_before: None,
        context: Json::new(json!({})),
        created_by: Ref::new(tester),
    };
    let ready = trx.create(&titled("Cap the backoff".into(), undated)).await?.0.id();
    let told = trx
        .create(&sparse::Notification {
            project: graph.project(),
            recipient: Ref::new(agent),
            notification_type: NotificationType::TaskProposed,
            status: NotificationStatus::Unread,
            priority: MessagePriority::Later,
            target: Json::new(json!({"type": "Task", "id": ready.to_base64()})),
            originator: Json::new(json!({})),
        })
        .await?
        .id();
    trx.commit().await?;
    drop(client);

    let text =
        s.text(&s.alpha, Some("main"), &["context", "--format", "text", "--include", "questions,unread,ready"])?;
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines.contains(&format!("{} from @tester:", short_id(&empty)).as_str()), "{text}");
    assert!(lines.contains(&format!("{} Cap the backoff", short_id(&ready)).as_str()), "{text}");
    assert!(lines.iter().any(|line| line.starts_with(&format!("{} ", short_id(&told)))), "{text}");
    assert!(!text.contains("could not be read"), "{text}");
    Ok(())
}

/// What a reset gives back first: the hook prints the agent's active intentions before everything
/// else, each once though two of its principals hold one, one its principal of beta alone holds
/// after those of alpha's, each in its speaker's words with the day they were written down, one
/// recorded with no words with the day alone, one of another project named with it, and one since
/// fulfilled in one line with the command that takes it off; an unassigned one is gone; and the
/// JSON gives them as records of kind `intention`.
#[test]
fn the_hook_prints_the_agents_active_intentions_first_in_their_speakers_words() -> Result<()> {
    let s = Scratch::new()?;
    s.json(&s.alpha, Some("main"), &["principal", "add", "impl-sam", "--role", "implementer"])?;
    s.json(&s.beta, Some("main"), &["principal", "add", "impl-sam", "--role", "implementer"])?;
    let create =
        |dir: &Path, title: &str, words: &str| s.made(dir, None, &["intention", "create", title, "--words", words]);
    let ours = create(&s.alpha, "Readers keep their place", "the list stays\nwhere I left it")?;
    let theirs = create(&s.beta, "Builds stay under a minute", "release builds")?;
    let done = create(&s.alpha, "Name the page", "a short name")?;
    let dropped = create(&s.alpha, "Draw the panel", "")?;
    let betas = create(&s.beta, "Logs name their run", "")?;
    for id in [&ours, &theirs, &done, &dropped] {
        s.json(&s.alpha, Some("main"), &["intention", "assign", id])?;
    }
    s.json(&s.beta, Some("main"), &["intention", "assign", &ours])?;
    s.json(&s.beta, Some("main"), &["intention", "assign", &betas])?;
    s.json(&s.alpha, None, &["intention", "fulfil", &done])?;
    s.json(&s.alpha, Some("main"), &["intention", "unassign", &dropped])?;
    let shown = s.json(&s.alpha, None, &["intention", "show", &ours])?;
    let day = fwd_core::decision_log::date(shown["created"].as_i64().ok_or_else(|| anyhow!("no created"))?);
    let short = |id: &String| short_id(&id.parse::<EntityId>().expect("an id"));

    let hook = s.text(&s.alpha, Some("main"), &["context", "--format", "hook"])?;
    let expected = format!(
        "Active Intentions (3):
{} Readers keep their place
  @tester, {day}:
    the list stays
    where I left it
{} Builds stay under a minute in beta
  @tester in beta, {day}:
    release builds
{} Name the page [fulfilled]: still assigned to you; `fwd intention unassign {}` takes it off
{} Logs name their run
  @tester, {day}
fwdcentaur context for impl-sam (implementer) in alpha",
        short(&ours),
        short(&theirs),
        short(&done),
        short(&done),
        short(&betas)
    );
    assert!(hook.starts_with(&expected), "{hook}");
    assert!(!hook.contains("Draw the panel"), "unassigned: {hook}");

    let json = s.json(&s.alpha, Some("main"), &["context"])?;
    let section = &json["sections"][0];
    assert_eq!(section["section"], "active_intentions", "{json}");
    let records = section["records"].as_array().ok_or_else(|| anyhow!("no records in {json}"))?;
    let kinds: Vec<&Value> = records.iter().map(|r| &r["kind"]).collect();
    assert_eq!(kinds, [&json!("intention"); 4]);
    assert_eq!(
        (&records[0]["words"], &records[1]["project"]["name"]),
        (&json!("the list stays\nwhere I left it"), &json!("beta"))
    );
    Ok(())
}

/// An assignment that cannot be followed costs the agent nothing else: one of an id that names
/// nothing, and one whose relation has no creation time, as a writer that left the field out
/// stores one, are counted as intentions that could not be read, the least of their ids named,
/// and the rest of what the agent holds is printed.
#[tokio::test]
async fn an_assignment_that_cannot_be_followed_is_counted_and_the_rest_printed() -> Result<()> {
    let s = Scratch::new()?;
    s.json(&s.alpha, Some("main"), &["principal", "add", "impl-sam", "--role", "implementer"])?;
    let words = ["intention", "create", "Readers keep their place", "--words", "the list stays"];
    let ours: EntityId = s.made(&s.alpha, None, &words)?.parse().map_err(|e| anyhow!("{e:?}"))?;
    s.json(&s.alpha, Some("main"), &["intention", "assign", &ours.to_base64()])?;
    let client = s.client(&s.alpha).await?;
    let graph = &client.graph;
    let agent =
        naming::principal_named(graph, "impl-sam", None).await?.map(|p| p.id()).ok_or_else(|| anyhow!("no agent"))?;
    let gone = EntityId::from_bytes([0; 32]);
    let trx = graph.begin();
    trx.create(&Relation {
        project: graph.project(),
        kind: RelationKind::AssignedTo,
        from_id: gone,
        to_id: agent,
        status: RelationStatus::Accepted,
        created_by: Ref::new(agent),
        created: 1,
        via: Json::new(json!({})),
        note: None,
        position: None,
        closed_by: None,
        closed: None,
        closed_reason: None,
        last_used: None,
    })
    .await?;
    trx.commit().await?;
    let ctx = client.node.context_async(ankurah::policy::DEFAULT_CONTEXT).await?;
    let trx = ctx.begin();
    trx.create(&sparse::Relation {
        project: graph.project(),
        kind: RelationKind::AssignedTo,
        from_id: ours,
        to_id: agent,
        status: RelationStatus::Accepted,
        created_by: Ref::new(agent),
        via: Json::new(json!({})),
    })
    .await?;
    trx.commit().await?;
    drop(client);

    let text = s.text(&s.alpha, Some("main"), &["context", "--format", "text"])?;
    assert!(
        text.starts_with(&format!("Active Intentions (1):\n{} Readers keep their place\n", short_id(&ours))),
        "{text}"
    );
    let counted = format!("2 intentions assigned to you could not be read, the first {}", short_id(&gone));
    assert!(text.lines().any(|line| line == counted), "{text}");
    assert!(text.contains("\nfwdcentaur context for impl-sam (implementer) in alpha."), "{text}");
    Ok(())
}
