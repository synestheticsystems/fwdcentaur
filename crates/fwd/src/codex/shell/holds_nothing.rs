//! What a Codex thread's `fwd context` says where no principal at work is bound to the thread in any
//! project: how it names itself, how its own principal comes back where that one has retired, and what
//! keeps it from a principal where its id is bound under another session.

use super::principals::{names_itself, split_steps, unless_its_role_is_held, A_PERSON_HERE};
use crate::agent_context::none_at_work::{InProject, Told};
use anyhow::Result;
use fwd_core::subject::{self, Agent};

/// What `thread`, which no principal at work is bound to in any of `projects`, those of the node, is told.
/// A project in which its id is bound to one at work under another session comes first, since what the
/// thread did before is there. Where the command runs in no project, the command that names the thread
/// leaves the project to it.
pub(crate) fn told(thread: &Agent, projects: &[InProject]) -> Result<Told> {
    let (mut split, mut come_back) = (Vec::new(), Vec::new());
    for project in projects {
        let own = project.retired.as_ref().map(|retired| &retired.principal);
        if let Some(why) = split_steps(thread, &project.principals, own, &project.project_flag)? {
            split.push(match project.project_flag.as_str() {
                "" => why,
                _ => format!("in project {}, {why}", project.name),
            });
        } else if let (Some(own), Some(comes_back)) = (own, project.comes_back()?) {
            come_back.push(match unless_its_role_is_held(own) {
                "" => comes_back,
                unless => format!("{comes_back},{unless}"),
            });
        }
    }
    let subject = thread.to_string();
    let mut told = if !split.is_empty() {
        let all = [split, come_back].concat().join("; ");
        Told { line: all.clone(), fix: all }
    } else if !come_back.is_empty() {
        Told::of_retired(&subject, &come_back)
    } else {
        let fix = match projects.iter().find(|project| project.here) {
            Some(here) => format!("name yourself and select your role, {}", names_itself(&here.project_flag)),
            None => format!(
                "name yourself and select your role in the project you work in, {}",
                names_itself("--project <project> ")
            ),
        };
        Told { line: format!("no principal is bound to {} in any project; {fix}", subject::words(&subject)), fix }
    };
    told.line.push_str(A_PERSON_HERE);
    told.fix.push_str(A_PERSON_HERE);
    Ok(told)
}
