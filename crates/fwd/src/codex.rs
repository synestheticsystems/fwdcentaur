//! What fwd knows of Codex, whichever door one of its threads comes through: the issuer of the threads'
//! subjects, how a person is told what one is, and the refusal to make one thread two agents. The
//! daemon's MCP endpoint reads the thread that calls a tool from the call's metadata (`mcp::caller`),
//! and the command line the thread whose shell a command is typed in from the environment ([`shell`]).

pub(crate) mod shell;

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
/// and its work split between two. A retired principal counts for nothing here, so a person who retires
/// the old one lets the thread be made anew; no command moves a principal to another session.
pub fn refuse_split(principals: &[PrincipalView], thread: &Agent) -> Result<()> {
    for p in principals {
        // A retired principal does not split the thread: the person retired it.
        if !p.active().unwrap_or(false) {
            continue;
        }
        let Some(bound) = bound_agent(p) else { continue };
        if thread.has_its_id_in_another_session(&bound) {
            bail!(
                "this thread, {}, is bound to @{} as {bound}, under another session than this call's ({}): fwd refuses rather than make the thread a second principal. No command moves a principal to another session; a person can retire @{} in a terminal (`fwd principal retire {}`), and the thread's next call that needs one then makes it anew under this session, its earlier work staying with @{}",
                thread.id(),
                p.handle()?,
                thread.session().key(),
                p.handle()?,
                p.id().to_base64(),
                p.handle()?
            );
        }
    }
    Ok(())
}

/// The agent `principal` is bound to: none where it is bound to none, or to what is no agent's subject.
fn bound_agent(principal: &PrincipalView) -> Option<Agent> {
    principal.subject().ok().flatten().and_then(|subject| Agent::read(&subject))
}
