//! The agent a command carries: which agent of which harness runs it, asked of the recognizer of each
//! harness (`claude_code`, `codex::shell`), and the two questions the command line asks of an agent of
//! either, its subject and the principal it acts as in the project the command runs in
//! (docs/design/agents-and-inbox.md, "An agent's identity"). What one harness alone has, such as the
//! desktop app's record of a session or a command its hook runs, is asked of its recognizer.

use crate::{bound_here, claude_code, codex, subject_of, App, Cli, Command, PrincipalCommand};
use anyhow::Result;
use fwd_core::daemon::Client;
use fwd_core::model::PrincipalView;
use fwd_core::ops::NameTaken;
use fwd_core::session_key::Key;
use fwd_core::subject::{Agent, SeveralNotRetired};

/// fwd's commands that are no agent's, by their first word: they act for the machine or its person.
/// Maintenance (`admin`), the daemon (`daemon`), joining or creating a project and recording the
/// person (`init`), the page, which can put the daemon on the LAN (`ui`), and the machine's index of
/// projects (`project`).
pub(crate) const NOT_FOR_AN_AGENT: &[&str] = &["admin", "daemon", "init", "ui", "project"];

/// The agent a command carries, by the recognizer that read it.
#[derive(Debug, Clone)]
pub(crate) enum CarriedAgent {
    /// The agent the fwd plugin stamped the command with, or whose hook runs it.
    ClaudeCode(claude_code::AgentIds),
    /// The thread the command was typed in the shell of.
    Codex(Agent),
}

/// The agent a command carries in the project it runs in.
pub(crate) struct AgentHere {
    pub subject: String,
    /// The principal of the project bound to the subject, retired or not: none while the agent has
    /// not named itself there.
    pub principal: Option<PrincipalView>,
}

impl CarriedAgent {
    /// The agent this command, whose words are `words` (`task create`), carries: `hook`'s, the agent
    /// whose hook runs it, else the one its stamp names, else the Codex thread whose shell it was typed
    /// in, for a command that is an agent's ([`NOT_FOR_AN_AGENT`]). In a Claude Code session no Codex
    /// thread is looked for: each harness can be started from the other's shell, the environment does
    /// not tell which is inside, and there a command that carries no stamp is the session's.
    ///
    /// A shell that says but half of the thread it is fails a command that `asks_who_runs_it`, which would
    /// otherwise act as the person (docs/DECISIONS.md, D141); any other runs there as in a shell of no thread.
    pub fn of_this_command(
        hook: Option<claude_code::AgentIds>,
        words: &str,
        asks_who_runs_it: bool,
    ) -> Result<Option<CarriedAgent>> {
        let attested = match hook {
            Some(ids) => Some(ids),
            None => claude_code::agent_ids::stamped_here()?,
        };
        if let Some(ids) = attested {
            return Ok(Some(CarriedAgent::ClaudeCode(ids)));
        }
        let no_agents = words.split(' ').next().is_some_and(|word| NOT_FOR_AN_AGENT.contains(&word));
        if no_agents || claude_code::agent_ids::in_a_session() {
            return Ok(None);
        }
        match codex::shell::thread_here() {
            Ok(thread) => Ok(thread.map(CarriedAgent::Codex)),
            Err(half) if asks_who_runs_it => Err(half),
            Err(_) => Ok(None),
        }
    }

    /// The agent's subject, and the key of its session where its harness gives the session one, as the
    /// daemon `client` joined finds it ([`subject_of`]).
    pub async fn subject(&self, client: &Client) -> Result<(String, Option<Key>)> {
        match self {
            CarriedAgent::ClaudeCode(ids) => {
                let (subject, key) = subject_of(client, ids).await?;
                Ok((subject, Some(key)))
            }
            CarriedAgent::Codex(thread) => Ok((thread.to_string(), None)),
        }
    }

    /// The agent, whose subject is `subject`, as the command `cli` carries it in the project of
    /// `client`'s graph: none where the command runs there as one that carries no agent, as a Codex
    /// thread's given a name to act as does ([`codex::shell::here`]) and a Claude Code agent's never
    /// does. Only a Claude Code agent's principal is first moved to it from a conversation of its
    /// session ([`bound_here`]), and not for `principal bind`, which asks for the one that is bound as
    /// the graph has it. A Codex thread's refusal gives a command with `project_flag` in it
    /// (`App::project_flag_if_needed`).
    pub async fn here(
        &self,
        client: &Client,
        cli: &Cli,
        subject: &str,
        project_flag: &str,
    ) -> Result<Option<AgentHere>> {
        match self {
            CarriedAgent::ClaudeCode(_) => {
                let binds = matches!(cli.command, Command::Principal { command: PrincipalCommand::Bind { .. } });
                let principal = bound_here(client, subject, !binds).await?;
                Ok(Some(AgentHere { subject: subject.to_string(), principal }))
            }
            CarriedAgent::Codex(thread) => {
                let named = cli.act_as.is_some();
                codex::shell::here(thread, subject, &client.graph, &cli.command, named, project_flag).await
            }
        }
    }
}

/// `error`, which `fwd principal add`, run as `app` says, ends with: where it gives the bind that takes over
/// the principal whose name is taken, with the project that bind needs where the command was typed, and for
/// a Codex thread's own command with the way of a person who typed it.
pub(crate) fn with_its_bind_here(mut error: anyhow::Error, app: &App) -> anyhow::Error {
    if let Some(bind) = error.downcast_mut::<NameTaken>().and_then(|taken| taken.taken_over_by.as_mut()) {
        bind.project_flag.clone_from(&app.project_flag_if_needed);
        if app.codex_thread.is_some() {
            bind.then = codex::shell::principals::A_PERSON_HERE;
        }
    }
    error
}

/// `error`, which a command ends with or says, with what the agent's harness alone can say of it added:
/// where it refuses an agent that several principals are bound to, how the agent retires one itself, for
/// an agent of a harness that has a recognizer.
pub(crate) fn with_its_own_way_out(mut error: anyhow::Error) -> anyhow::Error {
    if let Some(several) = error.downcast_mut::<SeveralNotRetired>() {
        several.by_itself = if claude_code::agent_ids::ISSUER.issued(&several.subject) {
            Some(claude_code::principals::RETIRES_ONE_BY_ITSELF)
        } else if codex::ISSUER.issued(&several.subject) {
            Some(codex::shell::principals::RETIRES_ONE_BY_ITSELF)
        } else {
            None
        };
    }
    error
}
