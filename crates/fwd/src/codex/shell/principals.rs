//! What a Codex thread alone can do about the principals bound to it, or to none, for the sentences that
//! refuse a command over them (docs/design/agents-and-inbox.md, "A Codex thread's shell"): retire one
//! itself where two are bound to it, and have a person bind it another where its own has retired.

use crate::{App, Command, PrincipalCommand};
use anyhow::Result;
use fwd_core::subject::Agent;
use fwd_core::{naming, ops};

/// How a Codex thread that two principals which are not retired are bound to retires the one it is not
/// itself: each of its commands that names nobody is refused, and one with `--as` runs in its shell.
pub const RETIRES_ONE_BY_ITSELF: &str = ", or the thread itself does from its shell, where a command given `--as` is not refused, naming the one it is (`fwd --as <its id> principal retire <the other's id>`)";

/// What `thread`, whose own principal has retired, is told beside how that one comes back where `command`
/// asks to bind it to another: the retired one holds the thread still, so neither leaving it retired nor
/// bringing it back lets the thread bind the other; and the person's command that does, where there is
/// one (`ops::admin_bind_refusal`). Empty for any other command, and where the principal asked for is
/// nobody's or is the thread's already.
pub async fn held_still(app: &App, thread: &Agent, command: &Command) -> Result<String> {
    let Command::Principal { command: PrincipalCommand::Bind { handle } } = command else {
        return Ok(String::new());
    };
    let (graph, name, subject) = (app.graph(), naming::bare(handle), thread.to_string());
    let Some(asked) = naming::principal_named(graph, name, None).await? else { return Ok(String::new()) };
    if asked.subject().ok().flatten().as_deref() == Some(&subject) {
        return Ok(String::new());
    }
    let (principals, asked_for) = (ops::principals(graph).await?, asked.handle()?);
    Ok(match ops::admin_bind_refusal(graph, &principals, &asked, thread).await? {
        None => format!(
            "; it still holds this thread, to which only a person binds @{asked_for}: `fwd {}admin bind {name} --subject {subject}`",
            app.project_flag_if_needed
        ),
        Some(_) => format!(
            "; it still holds this thread, and no command binds @{asked_for} to it: the person's `fwd admin bind` takes only a lead at work that no agent is bound to, in a session with no other lead"
        ),
    })
}
