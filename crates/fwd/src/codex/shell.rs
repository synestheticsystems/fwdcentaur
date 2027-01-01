//! The recognizer of a Codex thread's shell: which thread a command was typed in the shell of, and
//! whether the command carries that thread in the project it runs in.
//!
//! Codex sets two variables for every command a thread runs in its shell. Nothing attests them: a
//! process running as the same user sets them as easily as it runs `fwd --as`. So a typed `--as` is
//! not held against the thread's own principal, as it is against a stamped agent's: `--as` and FWD_AS
//! name whom the command acts as, as in any other shell, and a command acts as the thread's own
//! principal only where neither is given and the thread has one at work ([`here`]).
//!
//! A Codex thread has no session key (`fwd_core::session_key`): no conversation is recorded for it,
//! and no principal is moved to its subject.

mod bind_hint;
pub(crate) mod principals;
pub(crate) mod told;

use super::{bound_agent, refuse_split, ISSUER};
use crate::carried_agent::{with_its_own_way_out, AgentHere};
use crate::{principal_json, Command, PrincipalCommand};
use anyhow::Result;
use fwd_core::model::{PrincipalKind, PrincipalView};
use fwd_core::project_graph::ProjectGraph;
use fwd_core::subject::{self, Agent};
use fwd_core::{naming, ops};
use serde_json::{json, Value};

/// The variable Codex sets, for every command a thread runs, to the id of the thread at the root of
/// its session tree.
const SESSION_VAR: &str = "CODEX_SESSION_ID";

/// The variable Codex sets, for every command a thread runs, to the thread's own id.
const THREAD_VAR: &str = "CODEX_THREAD_ID";

/// What a thread does in its shell, where nothing makes it a principal by itself, once the principal that
/// would split it in two has retired ([`refuse_split`]).
const RUNS_IT_AGAIN: &str = "runs this same command again, which gives it one under this session";

/// The thread whose shell this command was typed in, from this process's environment ([`from_env`]).
pub fn thread_here() -> Option<Agent> {
    let var = |name: &str| std::env::var(name).ok();
    from_env(var(SESSION_VAR).as_deref(), var(THREAD_VAR).as_deref())
}

/// The thread whose shell runs a command, given the values of [`SESSION_VAR`] and [`THREAD_VAR`], by
/// the subject the daemon's MCP endpoint gives it. None unless both are ids a subject can hold: what
/// one of them alone names is no thread, and the command runs as in any other shell.
fn from_env(session: Option<&str>, thread: Option<&str>) -> Option<Agent> {
    ISSUER.agent(session?, thread?).ok()
}

/// `thread`, whose subject is `subject`, as `command`, typed in its shell with a principal named by `--as`
/// or FWD_AS or with none (`named`), carries it in the project of `graph`. None where the command runs
/// there as one that carries no agent:
///
/// - with a principal named, which it acts as. `principal bind` alone carries the thread then, since
///   it binds the principal named to it, and is refused where that would split the thread in two
///   ([`refuse_split`]);
/// - with none named, while no principal at work is bound to the thread in the project. `principal
///   add` carries the thread by a rule of its own ([`adds_itself`]), and where it would bring the
///   thread's retired principal back it is refused as a bind is where that would split the thread.
///
/// The refusal's command has `project_flag` in it, for the folder the refused one was typed in.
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
    let principals = ops::principals(graph).await?;
    let at_work = subject::bound_to(&principals, subject).iter().any(|p| p.active().unwrap_or(false));
    if binds {
        refuse_split(&principals, thread, project_flag, RUNS_IT_AGAIN)?;
    } else if let Command::Principal { command: PrincipalCommand::Add { handle, .. } } = command {
        if !adds_itself(thread, graph, &principals, handle).await? {
            return Ok(None);
        }
        // What it makes or brings back is then at work.
        if !at_work {
            refuse_split(&principals, thread, project_flag, RUNS_IT_AGAIN)?;
        }
    } else if !at_work {
        return Ok(None);
    }
    let principal = subject::principal_among(&principals, subject)?;
    Ok(Some(AgentHere { subject: subject.to_string(), principal }))
}

/// Whether `fwd principal add <name>`, typed in the shell of `thread` with no principal named to act
/// as, is the thread naming itself: where none of `principals`, the project's, is bound to the thread's
/// id, retired or under another session, so that the one it makes is the thread's; or where `name` is
/// one that is bound to the thread, which then adds itself again, to come back or to change its role. A
/// thread that is a principal already and gives another name makes one for somebody else, and a person's
/// name is no thread's: the command adds the person again.
async fn adds_itself(thread: &Agent, graph: &ProjectGraph, principals: &[PrincipalView], name: &str) -> Result<bool> {
    let named = naming::principal_named(graph, naming::bare(name), None).await?;
    if let Some(p) = &named {
        if p.kind()? == PrincipalKind::Human {
            return Ok(false);
        }
    }
    let has_its_id = |bound: Agent| bound == *thread || thread.has_its_id_in_another_session(&bound);
    if !principals.iter().filter_map(bound_agent).any(has_its_id) {
        return Ok(true);
    }
    Ok(named.as_ref().and_then(bound_agent).is_some_and(|bound| bound == *thread))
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
        let root = from_env(Some("s1"), Some("s1")).expect("a thread");
        assert_eq!(root.to_string(), "codex:s1/s1");
        assert!(root.is_own_thread());
        let spawned = from_env(Some("s1"), Some("t2")).expect("a thread");
        assert_eq!(spawned.to_string(), "codex:s1/t2");
        assert!(!spawned.is_own_thread());
        for (session, thread) in [
            (None, None),
            (Some("s1"), None),
            (None, Some("t2")),
            (Some(""), Some("t2")),
            (Some("s1"), Some("")),
            (Some("s/1"), Some("t2")),
            (Some("s1"), Some("t 2")),
        ] {
            assert_eq!(from_env(session, thread), None, "{session:?} {thread:?}");
        }
    }
}
