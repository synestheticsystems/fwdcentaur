//! The line that tells a Codex thread how to become the principal it works as by `--as`: a thread
//! nobody is bound to runs every such command as it always did, so nothing else would tell it.

use super::refuse_split;
use crate::{App, Cli, Format};
use anyhow::Result;
use fwd_core::model::PrincipalView;
use fwd_core::subject::Agent;
use fwd_core::{naming, ops};

/// A command typed in a thread's shell that acts as the principal a name gives, after which the line
/// may be due.
pub(crate) struct BindHint {
    thread: Agent,
    /// The name `--as` or FWD_AS gives.
    named: String,
    /// The project the command ran in, where a command typed in the same place next runs in another
    /// unless it names this one.
    elsewhere: Option<String>,
}

impl BindHint {
    /// What the line is decided by once the command `cli`, which runs as `app` says, has run: none for
    /// a command that is no thread's, or that carries its thread, as `principal bind` does, or that
    /// names nobody to act as. None for a hook's command either, whose standard error nobody reads
    /// while it succeeds. `project_typed` is whether `--project` was typed.
    pub(crate) fn after(app: &App, cli: &Cli, project_typed: bool) -> Option<BindHint> {
        if app.subject.is_some() || app.format == Format::Hook {
            return None;
        }
        let elsewhere = project_typed || app.placed_in.is_some();
        Some(BindHint {
            thread: app.codex_thread.clone()?,
            named: cli.act_as.clone()?,
            elsewhere: elsewhere.then(|| app.project.name.clone()),
        })
    }

    /// The line, where the command it names would bind the principal to the thread: none where that
    /// principal is retired, which binding would not bring back, or where the bind is refused. Read from
    /// the project's principals as the command left them.
    pub(crate) async fn line(&self, app: &App) -> Result<Option<String>> {
        let principals = ops::principals(app.graph()).await?;
        let Some(p) = self.acted_as(app, &principals) else { return Ok(None) };
        if !p.active()? || refuse_split(&principals, &self.thread).is_err() {
            return Ok(None);
        }
        let subject = self.thread.to_string();
        if ops::bind_refusal(app.graph(), &principals, p, &subject, Some(p.id())).await?.is_some() {
            return Ok(None);
        }
        let handle = p.handle()?;
        // A name two principals share names neither, and the command would be refused.
        if naming::by_name(&principals, &handle, None).len() > 1 {
            return Ok(None);
        }
        let project = self.elsewhere.as_ref().map(|name| format!("--project '{name}' ")).unwrap_or_default();
        Ok(Some(format!(
            "fwd: @{handle} is bound to no agent. If it is this thread's own principal, `fwd --as {handle} {project}principal bind {handle}` binds it to this thread ({subject}), once: the session's page then shows its work, and its commands need no `--as`."
        )))
    }

    /// The principal the command acted as: among `principals`, the one it found as it started, whatever
    /// its name is since, or the one whose name it gave, which a `principal add` may just have made.
    fn acted_as<'a>(&self, app: &App, principals: &'a [PrincipalView]) -> Option<&'a PrincipalView> {
        match app.acting {
            Some(acting) => principals.iter().find(|p| p.id() == acting),
            None => match naming::by_name(principals, &self.named, None)[..] {
                [one] => Some(one),
                _ => None,
            },
        }
    }
}
