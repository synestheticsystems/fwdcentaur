//! What `fwd context` tells an agent that runs it while no principal at work is bound to it in any
//! project, where what the agent is told turns on the principals of each: that its own have retired, and
//! the command that brings each back. What a Codex thread is told is worded by its recognizer
//! (`codex::shell::holds_nothing::told`).

use crate::{come_back_command, runs_in, succession};
use ankurah::EntityId;
use anyhow::Result;
use fwd_core::model::PrincipalView;
use fwd_core::project_graph::ProjectGraph;
use fwd_core::subject;
use fwd_core::working_set::Known;
use uuid::Uuid;

/// What an agent that no principal at work is bound to is told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Told {
    /// Why there is nothing to show, and what the agent does about it: the line of the text.
    pub line: String,
    /// What the agent does about it, for the JSON.
    pub fix: String,
}

/// A project of the node, as it concerns an agent that no principal at work there is bound to.
pub(crate) struct InProject {
    pub name: String,
    /// What a command that is to run in the project names it by: nothing where the directory finds it.
    pub project_flag: String,
    /// Whether the command runs in it.
    pub here: bool,
    pub principals: Vec<PrincipalView>,
    /// The agent's own principal there, where it has one, which is retired.
    pub retired: Option<Retired>,
}

/// A principal bound to an agent that has retired.
pub(crate) struct Retired {
    pub principal: PrincipalView,
    /// The principal that carries on its job, as [`succession`] says it: empty where none does.
    succession: String,
}

impl InProject {
    /// Each project of the node for the agent `subject`, the one the command runs in (`here`, by its
    /// record) first, then by name. `directory` is the project the directory finds.
    pub(super) async fn each(
        graph: &ProjectGraph,
        subject: &str,
        here: Option<EntityId>,
        directory: Option<Uuid>,
    ) -> Result<Vec<InProject>> {
        let mut each = Vec::new();
        for (project, principals) in Known::read(graph).await?.projects {
            let retired = match subject::principal_among(&principals, subject)? {
                Some(principal) if !principal.active()? => {
                    let succession = succession(&graph.graph_of_project(&project), &principal).await?;
                    Some(Retired { principal, succession })
                }
                _ => None,
            };
            let project_flag = match directory == Some(project.uuid) {
                true => String::new(),
                false => format!("{} ", runs_in::project_flag(&project.name)),
            };
            each.push(InProject {
                here: here == Some(project.record),
                name: project.name,
                project_flag,
                principals,
                retired,
            });
        }
        each.sort_by_key(|project| !project.here);
        Ok(each)
    }

    /// That the agent's own principal here is retired, and the command that brings it back: none where the
    /// agent has none here.
    pub(crate) fn comes_back(&self) -> Result<Option<String>> {
        let Some(Retired { principal, succession }) = &self.retired else { return Ok(None) };
        let (handle, name) = (principal.handle()?, &self.name);
        let command = come_back_command(principal, &self.project_flag)?;
        Ok(Some(format!("@{handle} in {name} is retired{succession}, and comes back with {command}, run as it")))
    }
}

impl Told {
    /// What the agent `subject` is told whose own principals in `projects` have retired, where
    /// `come_back` says of each that it has and how it comes back.
    pub(crate) fn of_retired(subject: &str, come_back: &[String]) -> Told {
        let fix = come_back.join("; ");
        let agent = subject::words(subject);
        Told { line: format!("no principal at work is bound to {agent} in any project: {fix}"), fix }
    }
}
