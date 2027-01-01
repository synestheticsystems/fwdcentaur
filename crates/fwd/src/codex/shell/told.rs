//! What a Codex thread is told on standard error once a command typed in its shell has done its work,
//! where the command's own answer does not say what it means for the thread.

use super::bind_hint::BindHint;
use crate::{App, Cli, Command, Format, PrincipalCommand};
use anyhow::Result;
use fwd_core::model::PrincipalView;
use fwd_core::subject::{self, Agent};

/// A command after which a thread may be told something, by what it is told.
pub(crate) enum Told {
    /// It acted as a principal by name: how the thread becomes that principal.
    HowToBind(BindHint),
    /// It was `principal add`, run as the thread while no principal at work was bound to it: that the
    /// principal it made or brought back is the thread's. One `principal add` typed without `--as`, for
    /// a helper say, makes a thread that works by `--as` the helper.
    NowBound(Agent),
}

impl Told {
    /// What `thread` may be told once the command `cli`, typed in its shell and run as `app` says, has
    /// run, read before it runs: nothing for a hook's, whose standard error nobody reads while it
    /// succeeds. `project_typed` is whether `--project` was typed.
    pub(crate) async fn after(thread: &Agent, app: &App, cli: &Cli, project_typed: bool) -> Result<Option<Told>> {
        if app.format == Format::Hook {
            return Ok(None);
        }
        if app.subject.is_none() {
            return Ok(BindHint::after(thread, app, cli, project_typed).map(Told::HowToBind));
        }
        let Command::Principal { command: PrincipalCommand::Add { .. } } = &cli.command else { return Ok(None) };
        let at_work = match app.acting {
            Some(own) => app.graph().get::<PrincipalView>(own).await?.active()?,
            None => false,
        };
        Ok((!at_work).then(|| Told::NowBound(thread.clone())))
    }

    /// The line the thread is told, by the project's principals as the command left them: none where
    /// nothing is to be said after all.
    pub(crate) async fn line(&self, app: &App) -> Result<Option<String>> {
        match self {
            Told::HowToBind(hint) => hint.line(app).await,
            Told::NowBound(thread) => {
                let bound = subject::principal_of(app.graph(), &thread.to_string()).await?;
                bound.map(|p| now_bound(&p, thread, &app.project.name)).transpose()
            }
        }
    }
}

/// The line that says that `p` is bound to `thread` now, in the project named `project`.
fn now_bound(p: &PrincipalView, thread: &Agent, project: &str) -> Result<String> {
    Ok(format!(
        "fwd: @{} is bound to this thread ({thread}) now: from here on the thread's commands in project `{project}` act as it where they give neither `--as` nor FWD_AS",
        p.handle()?
    ))
}
