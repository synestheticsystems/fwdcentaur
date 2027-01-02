//! What `fwd context` tells an agent that runs it while no principal at work is bound to it in any
//! project: how it comes to hold work, by what fwd knows of its session ([`ItsOwnWayIn`]), and where what it
//! is told turns on the principals of each project, that ([`word_nothing_to_show`]). An agent is bound project
//! by project, so it is told project by project: how it names itself in the one it works in, and where its own
//! principal has retired, which one and the command that brings it back. What a Codex thread is told is
//! worded by its recognizer (`codex::shell::none_at_work::told`).

use super::{NAME_YOURSELF, SUCCEED};
use crate::retired::{come_back_command, succession, unless_its_role_is_held};
use crate::{codex, runs_in};
use ankurah::EntityId;
use anyhow::Result;
use fwd_core::model::PrincipalView;
use fwd_core::project_graph::ProjectGraph;
use fwd_core::session_key::{NotVouched, Origin};
use fwd_core::subject::{self, Agent};
use fwd_core::working_set::Known;
use uuid::Uuid;

/// What an agent that no principal at work is bound to is told, where that is worded from the principals of
/// each project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NothingToShow {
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
    /// Each project of `known`, those of the node, for the agent `subject`, the one the command runs in
    /// (`here`, by its record) first, then by name. `directory` is the project the directory finds.
    pub(super) async fn each(
        graph: &ProjectGraph,
        known: Known,
        subject: &str,
        here: Option<EntityId>,
        directory: Option<Uuid>,
    ) -> Result<Vec<InProject>> {
        let mut each = Vec::new();
        for (project, principals) in known.projects {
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

    /// That the agent's own principal here is retired, and the command that brings it back, with what may
    /// keep it from coming back: none where the agent has none here.
    pub(crate) fn comes_back(&self) -> Result<Option<String>> {
        let Some(Retired { principal, succession }) = &self.retired else { return Ok(None) };
        let (handle, name) = (principal.handle()?, &self.name);
        let command = come_back_command(principal, &self.project_flag)?;
        let unless = match unless_its_role_is_held(principal) {
            "" => String::new(),
            unless => format!(",{unless}"),
        };
        Ok(Some(format!(
            "@{handle} in {name} is retired{succession}, and comes back with {command}, run as it{unless}"
        )))
    }
}

/// What keeps an agent from naming itself in a project, in words, with what lets it be a principal there.
pub(crate) struct HeldBack {
    /// Whether that is the project the command runs in.
    pub here: bool,
    pub words: String,
    /// Whether the words say themselves which agent they are about.
    pub names_the_agent: bool,
}

impl NothingToShow {
    /// What the agent `subject` is told whom `held` keeps from naming itself in some of `projects`, the one
    /// its command runs in first where it is among them, and who names itself in any other as
    /// `naming_itself` says. That comes first where the command runs in such a project, since it is what the
    /// agent does there, and last where it runs in none.
    pub(crate) fn where_held_back(
        subject: &str,
        projects: &[InProject],
        held: &[HeldBack],
        naming_itself: String,
    ) -> NothingToShow {
        let of_each = held.iter().map(|held| held.words.as_str()).collect::<Vec<_>>().join("; ");
        let agent = subject::words(subject);
        let nobody = format!("no principal at work is bound to {agent} in any project");
        let held_here = held.iter().any(|held| held.here);
        if !held_here && projects.iter().any(|project| project.here) {
            let fix = format!("{naming_itself}; {of_each}");
            return NothingToShow { line: format!("{nobody}; {fix}"), fix };
        }
        let fix = if held_here { of_each } else { format!("{of_each}; {naming_itself}") };
        let line = match held.first() {
            Some(first) if first.names_the_agent => fix.clone(),
            _ => format!("{nobody}: {fix}"),
        };
        NothingToShow { line, fix }
    }
}

/// What the harness of an agent that runs `fwd context` says of it, as far as what it is told turns on that.
#[derive(Debug, Clone)]
pub(super) enum ByHarness {
    /// It is this Codex thread, whose session has no key.
    Codex(Agent),
    /// It is an agent of Claude Code's, whose session's key comes from there.
    ClaudeCode(Origin),
}

impl ByHarness {
    /// Where the key of the agent's session comes from: nowhere where it has none.
    pub(super) fn origin(&self) -> Option<&Origin> {
        match self {
            ByHarness::Codex(_) => None,
            ByHarness::ClaudeCode(origin) => Some(origin),
        }
    }
}

/// How an agent that runs `fwd context` and is no principal comes to hold work, by what fwd knows of its
/// session.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum ItsOwnWayIn {
    /// It names itself. Its session is keyed by the desktop app's id, so a rewind or a `/clear` kept
    /// the session's principals and an agent bound to none is new to fwd; or it carries an app id
    /// whose record lists other conversations, as an engine started from inside a session does.
    /// Never succession, which the design ends where fwd knows the session (docs/DECISIONS.md,
    /// D277 and D278).
    NameItself,
    /// It names itself, or succeeds the agent whose work it carries on: keyed by its conversation, as
    /// in a terminal, it may be one relaunched, and fwd cannot tell.
    NameOrSucceed,
    /// It names nothing yet: it runs inside a desktop session fwd knows, whose record in the app does
    /// not list its conversation, as in the moments after a rewind or a `/clear` before the app writes
    /// the new conversation down, or as for an engine started from inside the session, which is an
    /// agent of its own; with what it is told then (`session_key::Origin::awaiting_the_app`), which a
    /// refused write tells it too.
    AwaitTheApp(String),
}

impl ItsOwnWayIn {
    /// The way of an agent whose session's key comes from `origin`: never by succession where the command
    /// carries an app id whose record lists anything, and never by naming itself inside a desktop session
    /// fwd knows.
    pub(super) fn of(origin: Option<&Origin>) -> ItsOwnWayIn {
        if let Some(words) = origin.and_then(Origin::awaiting_the_app) {
            return ItsOwnWayIn::AwaitTheApp(words);
        }
        match origin {
            Some(Origin::App) => ItsOwnWayIn::NameItself,
            Some(Origin::NotVouched { why: NotVouched::NotListed, known: false, .. }) => ItsOwnWayIn::NameItself,
            Some(Origin::NotVouched { .. } | Origin::Conversation) | None => ItsOwnWayIn::NameOrSucceed,
        }
    }

    /// The way as a sentence says it, where a command that names the agent needs `project_flag`.
    pub(super) fn words(&self, project_flag: &str) -> String {
        let names = format!("name yourself with `fwd {project_flag}{NAME_YOURSELF}`");
        match self {
            ItsOwnWayIn::NameItself => names,
            ItsOwnWayIn::NameOrSucceed => {
                format!("{names}, or `fwd {project_flag}{SUCCEED}` when this session carries on another's work")
            }
            ItsOwnWayIn::AwaitTheApp(words) => words.clone(),
        }
    }

    /// The way in a project where the agent has no principal: the one of `projects` its command runs in, or
    /// where it runs in none, one the command that names it leaves to the agent.
    fn in_a_project_with_none(&self, projects: &[InProject]) -> String {
        match (self, projects.iter().find(|project| project.here)) {
            (_, Some(here)) => self.words(&here.project_flag),
            (ItsOwnWayIn::AwaitTheApp(words), None) => words.clone(),
            (_, None) => format!("in a project where you have none, {}", self.words("--project <project> ")),
        }
    }
}

/// What the agent `subject`, which no principal at work is bound to, is told where that turns on the
/// principals of each project, which `known` holds: what Codex's recognizer words for a thread, and for an
/// agent of Claude Code's that its own have retired, and how it names itself elsewhere. None where the rest
/// of what fwd knows of the agent says what it is told ([`ItsOwnWayIn`]).
pub(super) async fn word_nothing_to_show(
    graph: &ProjectGraph,
    known: Known,
    subject: &str,
    by_harness: &ByHarness,
    here: Option<EntityId>,
    directory: Option<Uuid>,
) -> Result<Option<NothingToShow>> {
    let projects = InProject::each(graph, known, subject, here, directory).await?;
    let origin = match by_harness {
        ByHarness::Codex(thread) => return Ok(Some(codex::shell::none_at_work::told(thread, &projects)?)),
        ByHarness::ClaudeCode(origin) => origin,
    };
    let mut held = Vec::new();
    for project in &projects {
        held.extend(project.comes_back()?.map(|words| HeldBack { here: project.here, words, names_the_agent: false }));
    }
    Ok((!held.is_empty()).then(|| {
        let itself = ItsOwnWayIn::of(Some(origin)).in_a_project_with_none(&projects);
        NothingToShow::where_held_back(subject, &projects, &held, itself)
    }))
}
