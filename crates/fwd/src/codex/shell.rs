//! The recognizer of a Codex thread's shell: which thread a command was typed in the shell of, and
//! whether the command carries that thread in the project it runs in.
//!
//! Codex sets two variables for every command a thread runs in its shell. Nothing attests them: a
//! process running as the same user sets them as easily as it runs `fwd --as`. So a typed `--as` is
//! not held against the thread's own principal, as it is against a stamped agent's: `--as` and FWD_AS
//! name whom the command acts as, as in any other shell, and a command given neither is the thread's
//! ([`here`]): it acts as the principal bound to the thread, and as no one while none is. Where the shell
//! names but half a thread, a command given neither is refused ([`from_env`]).
//!
//! A Codex thread has no session key (`fwd_core::session_key`): no conversation is recorded for it,
//! and no principal is moved to its subject.

mod bind_hint;
pub(crate) mod holds_nothing;
pub(crate) mod principals;
pub(crate) mod told;

use super::{refuse_split, ISSUER};
use crate::carried_agent::{with_its_own_way_out, AgentHere};
use crate::{principal_json, Command, PrincipalCommand};
use anyhow::{bail, Result};
use fwd_core::ops;
use fwd_core::project_graph::ProjectGraph;
use fwd_core::subject::{self, Agent};
use serde_json::{json, Value};

/// The variable Codex sets, for every command a thread runs, to the id of the thread at the root of
/// its session tree.
const SESSION_VAR: &str = "CODEX_SESSION_ID";

/// The variable Codex sets, for every command a thread runs, to the thread's own id.
const THREAD_VAR: &str = "CODEX_THREAD_ID";

/// What a thread whose `principal bind` is refused does in its shell, where nothing makes it a principal by
/// itself, once the principal that would split it in two has retired ([`refuse_split`]).
const RUNS_IT_AGAIN: &str = "runs this same command again, which gives it one under this session";

/// The thread whose shell this command was typed in, from this process's environment ([`from_env`]). A
/// value that is no text is read as one that is no id, never as none.
pub fn thread_here() -> Result<Option<Agent>> {
    let var = |name: &str| std::env::var_os(name).map(|value| value.to_string_lossy().into_owned());
    from_env(var(SESSION_VAR).as_deref(), var(THREAD_VAR).as_deref())
}

/// The thread whose shell runs a command, given the values of [`SESSION_VAR`] and [`THREAD_VAR`], by
/// the subject the daemon's MCP endpoint gives it: none when neither is set, and refused when only one is,
/// or when either is no id a subject can hold, since no command should act as the person because fwd could
/// read but half of the thread that runs it. An empty value counts as unset, as one of Claude Code's stamp
/// does (`claude_code::agent_ids`).
fn from_env(session: Option<&str>, thread: Option<&str>) -> Result<Option<Agent>> {
    let [session, thread] = [session, thread].map(|value| value.filter(|value| !value.is_empty()));
    let is = |name: &str, value: Option<&str>| match value {
        None => format!("{name} is not set"),
        Some(value) if subject::valid_id(value) => format!("{name} is set"),
        Some(_) => format!("{name} is set to what is no id (1 to 128 letters, digits, `.`, `_` and `-`)"),
    };
    match (session, thread) {
        (None, None) => Ok(None),
        (Some(session), Some(thread)) if [session, thread].into_iter().all(subject::valid_id) => {
            ISSUER.agent(session, thread).map(Some)
        }
        _ => bail!(
            "{SESSION_VAR} and {THREAD_VAR} together name the Codex thread whose shell a command is typed in: here {}, and {}, so fwd cannot tell which thread, if any, runs this command. Give `--as <name>`, which says whom the command acts as, or set both variables, or neither",
            is(SESSION_VAR, session),
            is(THREAD_VAR, thread)
        ),
    }
}

/// `thread`, whose subject is `subject`, as `command`, typed in its shell with a principal named by `--as`
/// or FWD_AS or with none (`named`), carries it in the project of `graph`. None where the command runs
/// there as one that carries no agent, which is one that names a principal, and acts as it. `principal
/// bind` carries the thread even then, since it binds the principal named to it.
///
/// With none named, the command is the thread's whoever is bound to the thread, as a stamped command is
/// its Claude Code agent's: one from a thread nobody is bound to acts as no one, never as the person
/// (docs/DECISIONS.md, D141). A `principal bind` or `principal add` that would make the thread a second
/// principal is refused here, in the words a thread is told ([`refuse_split`],
/// [`principals::refuse_add`]); a command in them has `project_flag` in it, for the folder the refused one
/// was typed in.
pub(crate) async fn here(
    thread: &Agent,
    subject: &str,
    graph: &ProjectGraph,
    command: &Command,
    named: bool,
    project_flag: &str,
) -> Result<Option<AgentHere>> {
    let binds = matches!(command, Command::Principal { command: PrincipalCommand::Bind { .. } });
    if named && !binds {
        return Ok(None);
    }
    let all = ops::principals(graph).await?;
    if binds {
        refuse_split(&all, thread, project_flag, RUNS_IT_AGAIN)?;
    }
    let principal = subject::principal_among(&all, subject)?;
    // Each argument is named here, so that a new one is weighed for the refusal, which tells the thread to
    // give this same command a name to act as.
    if let Command::Principal {
        command: PrincipalCommand::Add { handle, role, succeeds, project_wide: _, display_name: _ },
    } = command
    {
        let adds = principals::Adds { name: handle, role: *role, succeeds: succeeds.as_deref() };
        principals::refuse_add(thread, graph, &all, principal.as_ref(), adds, project_flag).await?;
    }
    Ok(Some(AgentHere { subject: subject.to_string(), principal }))
}

/// What `fwd whoami` says of `thread` in the project of `graph`, whoever the command acts as: its
/// subject; its session by the name `fwd session view` takes; and the principal bound to it, or none.
/// Where two or more at work are bound to it none of them is the thread's, and `why` says so, as it says
/// whatever else kept the principal from being read: the command has found whom it acts as, which what
/// the thread is beside that does not fail.
pub(crate) async fn thread_json(thread: &Agent, graph: &ProjectGraph) -> Value {
    let subject = thread.to_string();
    let bound = async {
        match subject::principal_of(graph, &subject).await? {
            Some(bound) => principal_json(graph, &bound).await,
            None => Ok(Value::Null),
        }
    };
    let (principal, why) = match bound.await {
        Ok(principal) => (principal, None),
        Err(error) => (Value::Null, Some(format!("{:#}", with_its_own_way_out(error)))),
    };
    json!({"subject": subject, "session": thread.session().to_string(), "principal": principal, "why": why})
}

/// What [`thread_json`] gives, `thread`, as the one line `fwd whoami` prints of it for people.
pub(crate) fn thread_line(thread: &Value) -> String {
    let bound = match (thread["principal"]["handle"].as_str(), thread["why"].as_str()) {
        (Some(handle), _) if thread["principal"]["active"] == false => format!("bound to @{handle}, which is retired"),
        (Some(handle), _) => format!("bound to @{handle}"),
        (None, Some(why)) => why.to_string(),
        (None, None) => "bound to no principal of this project".to_string(),
    };
    let word = |field: &str| thread[field].as_str().unwrap_or_default().to_string();
    format!("{} of the session {}, {bound}", word("subject"), word("session"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_is_a_threads_where_both_variables_hold_an_id() {
        let thread = |session, thread| from_env(Some(session), Some(thread)).expect("ids").expect("a thread");
        let root = thread("s1", "s1");
        assert_eq!(root.to_string(), "codex:s1/s1");
        assert!(root.is_own_thread());
        let spawned = thread("s1", "t2");
        assert_eq!(spawned.to_string(), "codex:s1/t2");
        assert!(!spawned.is_own_thread());
        for (session, thread) in [(None, None), (Some(""), None), (None, Some("")), (Some(""), Some(""))] {
            assert_eq!(from_env(session, thread).expect("no thread"), None, "{session:?} {thread:?}");
        }
    }

    /// One variable without the other, or with what no subject can hold, is refused, with what each holds.
    #[test]
    fn half_a_thread_is_refused_with_which_half_is_there() {
        let (set, unset, no_id) =
            ("is set", "is not set", "is set to what is no id (1 to 128 letters, digits, `.`, `_` and `-`)");
        for (session, thread, of_session, of_thread) in [
            (Some("s1"), None, set, unset),
            (None, Some("t2"), unset, set),
            (Some(""), Some("t2"), unset, set),
            (Some("s1"), Some(""), set, unset),
            (Some("s/1"), Some("t2"), no_id, set),
            (Some("s1"), Some("t 2"), set, no_id),
            (Some("s\u{fffd}"), None, no_id, unset),
        ] {
            let why = from_env(session, thread).expect_err("half a thread").to_string();
            let says = format!("here CODEX_SESSION_ID {of_session}, and CODEX_THREAD_ID {of_thread}, so fwd cannot");
            assert!(why.contains(&says), "{session:?} {thread:?}: {why}");
        }
    }
}
