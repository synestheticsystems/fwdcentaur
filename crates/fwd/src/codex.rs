//! What fwd knows of Codex, whichever door one of its threads comes through: the issuer of the threads'
//! subjects, how a person is told what one is, and the refusal to make one thread two agents. The
//! daemon's MCP endpoint reads the thread that calls a tool from the call's metadata (`mcp::caller`),
//! and the command line the thread whose shell a command is typed in from the environment ([`shell`]).
//! What Codex charges for the plugin's tools, and how many it shows, is the tests' (`tool_budget`).

pub(crate) mod shell;
#[cfg(test)]
pub(crate) mod tool_budget;

use anyhow::{bail, Result};
use fwd_core::model::PrincipalView;
use fwd_core::subject::{Agent, Issuer};

/// The issuer of the subjects of Codex's threads (`fwd_core::subject`).
pub static ISSUER: Issuer = Issuer::new("codex");

/// What the subject of a Codex thread is and where it is read, as the person's bind (`fwd admin
/// bind`) says it to refuse any other.
pub const A_THREADS_SUBJECT: &str = "a Codex thread's subject, `codex:<session id>/<thread id>`, which `whoami` over the daemon's MCP endpoint gives the thread that calls it";

/// Refuses `thread` a principal under the session it carries where one of `principals`, those of a
/// project, that has not retired is bound to it under another: a Codex thread's id is its own in every
/// session, where the own thread of another harness's session may have the same id in each
/// (`subject::MAIN`). Codex keeps a thread's session across resumes in the build tested, and should
/// another build or path report another, the thread would otherwise get a second principal, its inbox
/// and its work split between two. No command moves a principal to another session; once a person has
/// retired the old one, by a command that has `project_flag` in it where it needs the project named,
/// `then` is what the thread does, at the door it came through, to have one under this session.
pub fn refuse_split(principals: &[PrincipalView], thread: &Agent, project_flag: &str, then: &str) -> Result<()> {
    match why_split(principals, thread, project_flag, then)? {
        Some(why) => bail!(why),
        None => Ok(()),
    }
}

/// What keeps `thread` from a principal while one at work is bound to its id under another session, and what
/// lets it have one, `then` being what the thread does last ([`refuse_split`]): none where there is no such
/// other.
fn why_split(principals: &[PrincipalView], thread: &Agent, project_flag: &str, then: &str) -> Result<Option<String>> {
    let Some((p, bound)) = bound_elsewhere(principals, thread) else { return Ok(None) };
    let handle = p.handle()?;
    Ok(Some(format!(
        "this thread, {}, is bound to @{handle} as {bound}, under another session than its present one ({}): fwd refuses rather than make the thread a second principal. No command moves a principal to another session; a person can retire @{handle} in a terminal (`fwd {project_flag}principal retire {}`), and the thread then {then}, its earlier work staying with @{handle}",
        thread.id(),
        thread.session().key(),
        p.id().to_base64()
    )))
}

/// The one of `principals` at work that is bound to `thread`'s id under another session than the one the
/// thread carries, and the agent it is bound to as. A retired one does not split the thread.
fn bound_elsewhere<'a>(principals: &'a [PrincipalView], thread: &Agent) -> Option<(&'a PrincipalView, Agent)> {
    let at_work = principals.iter().filter(|p| p.active().unwrap_or(false));
    at_work.filter_map(|p| Some((p, bound_agent(p)?))).find(|(_, bound)| thread.has_its_id_in_another_session(bound))
}

/// The agent `principal` is bound to: none where it is bound to none, or to what is no agent's subject.
fn bound_agent(principal: &PrincipalView) -> Option<Agent> {
    principal.subject().ok().flatten().and_then(|subject| Agent::read(&subject))
}
