//! What a Codex thread's `fwd context` says where no principal at work is bound to the thread in any
//! project: how it names itself, how its own principal comes back in a project where that one has retired,
//! and what keeps it from a principal in one where its id is bound under another session.

use super::principals::{naming_command, why_split_here, A_PERSON_HERE};
use crate::agent_context::none_at_work::{HeldBack, InProject, NothingToShow};
use anyhow::Result;
use fwd_core::subject::{self, Agent};

/// What `thread`, which no principal at work is bound to in any of `projects`, those of the node, is told.
/// Of the projects its command does not run in, one in which its id is bound to a principal at work under
/// another session comes first, since what the thread did before is there. Where the command runs in no
/// project, the command that names the thread leaves the project to it.
pub(crate) fn told(thread: &Agent, projects: &[InProject]) -> Result<NothingToShow> {
    let mut held = Vec::new();
    for project in projects {
        let own = project.retired.as_ref().map(|retired| &retired.principal);
        if let Some(why) = why_split_here(thread, &project.principals, own, &project.project_flag)? {
            let words = match project.project_flag.as_str() {
                "" => why,
                _ => format!("in project {}, {why}", project.name),
            };
            held.push(HeldBack { here: project.here, words, names_the_agent: true });
        } else if let Some(words) = project.comes_back()? {
            held.push(HeldBack { here: project.here, words, names_the_agent: false });
        }
    }
    held.sort_by_key(|held| (!held.here, !held.names_the_agent));
    let subject = thread.to_string();
    let itself = match projects.iter().find(|project| project.here) {
        Some(here) => format!("name yourself and select your role, {}", naming_command(&here.project_flag)),
        None => {
            let project = if held.is_empty() { "the project you work in" } else { "a project where you have none" };
            format!("name yourself and select your role in {project}, {}", naming_command("--project <project> "))
        }
    };
    let mut told = if held.is_empty() {
        let line = format!("no principal is bound to {} in any project; {itself}", subject::words(&subject));
        NothingToShow { line, fix: itself }
    } else {
        NothingToShow::where_held_back(&subject, projects, &held, itself)
    };
    told.line.push_str(A_PERSON_HERE);
    told.fix.push_str(A_PERSON_HERE);
    Ok(told)
}
