//! What a Codex thread is told on standard error once a command typed in its shell has done its work,
//! where the command's own answer does not say what it means for the thread.

use super::bind_hint::BindHint;
use crate::{App, Cli, Command, Format, PrincipalCommand};
use anyhow::Result;
use fwd_core::model::{AgentRole, PrincipalView};
use fwd_core::subject::{self, Agent};
use fwd_core::{naming, ops};

/// A command after which a thread may be told something, by what the command did.
pub(crate) enum Told {
    /// It acted as a principal by name: the thread is told how it becomes that principal.
    ActedByName(BindHint),
    /// It was `principal add`, run as the thread while no principal at work was bound to it: the thread is
    /// told that the principal it made or brought back is the thread's. One `principal add` typed without
    /// `--as`, for a helper say, makes a thread that works by `--as` the helper.
    Added(Agent),
    /// It was `principal bind` of the principal `named` names: where that one is retired, which the bind
    /// leaves it, the thread is told that its commands do not act as it until it is brought back.
    Bound { thread: Agent, named: String },
}

impl Told {
    /// What `thread` may be told once the command `cli`, typed in its shell and run as `app` says, has
    /// run, read before it runs: nothing for a hook's, whose standard error nobody reads while it
    /// succeeds.
    pub(crate) async fn after(thread: &Agent, app: &App, cli: &Cli) -> Result<Option<Told>> {
        if app.format == Format::Hook {
            return Ok(None);
        }
        if app.subject.is_none() {
            return Ok(BindHint::after(thread, cli).map(Told::ActedByName));
        }
        let Command::Principal { command } = &cli.command else { return Ok(None) };
        match command {
            PrincipalCommand::Add { .. } => {
                let at_work = match app.acting {
                    Some(own) => app.graph().get::<PrincipalView>(own).await?.active()?,
                    None => false,
                };
                Ok((!at_work).then(|| Told::Added(thread.clone())))
            }
            PrincipalCommand::Bind { handle } => {
                Ok(Some(Told::Bound { thread: thread.clone(), named: naming::bare(handle).to_string() }))
            }
            _ => Ok(None),
        }
    }

    /// The line the thread is told, by the project's principals as the command left them: none where
    /// nothing is to be said after all.
    pub(crate) async fn line(&self, app: &App) -> Result<Option<String>> {
        let thread = match self {
            Told::ActedByName(hint) => return hint.line(app).await,
            Told::Added(thread) | Told::Bound { thread, .. } => thread,
        };
        let Some(p) = subject::principal_of(app.graph(), &thread.to_string()).await? else { return Ok(None) };
        match self {
            Told::Bound { named, .. } if !p.active()? => retired_still(&p, named, thread, app).map(Some),
            Told::Added(_) => now_bound(&p, thread, app).map(Some),
            _ => Ok(None),
        }
    }
}

/// What `read`, a read for what a thread is told, gives: nothing where it failed, which leaves a trace and
/// fails no command, since what a thread is told is beside the command's work.
pub(crate) fn or_nothing<T>(read: Result<Option<T>>) -> Option<T> {
    read.unwrap_or_else(|error| {
        tracing::debug!("what the Codex thread would be told after its command: {error:#}");
        None
    })
}

/// The line that says that `p` is bound to `thread` now.
fn now_bound(p: &PrincipalView, thread: &Agent, app: &App) -> Result<String> {
    Ok(format!(
        "fwd: @{} is bound to this thread ({thread}) now: from here on the thread's commands in project `{}` act as it where they give neither `--as` nor FWD_AS",
        p.handle()?,
        app.project.name
    ))
}

/// The line that says that `p`, which `named` names, is bound to `thread` and is retired still, with the
/// command that brings it back: one that holds no role takes one as it comes back. Nothing refused the
/// bind for the role, which counts again only once `p` is back (`ops::add_principal`), so the line says
/// what that command may be refused for: a second lead of the session, or a second triage agent.
fn retired_still(p: &PrincipalView, named: &str, thread: &Agent, app: &App) -> Result<String> {
    let held = ops::role_of(p);
    let role = if held.is_none() { format!(" --role {}", ops::ROLE_WORDS) } else { String::new() };
    let unless = match held {
        Some(AgentRole::Implementer | AgentRole::Reviewer) => "",
        Some(AgentRole::Lead | AgentRole::Triage) | None => {
            " unless another holds its role (the lead of this thread's session, or the triage agent of what it serves)"
        }
    };
    Ok(format!(
        "fwd: @{} is bound to this thread ({thread}) and is retired still: `fwd {}principal add {named}{role}`, given neither `--as` nor FWD_AS, brings it back{unless}, and until then the thread's commands that give neither act as the person",
        p.handle()?,
        app.project_flag_if_needed
    ))
}
