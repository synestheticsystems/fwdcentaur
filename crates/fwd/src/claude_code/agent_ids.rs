//! What a command carries of the Claude Code agent that runs it. Claude Code gives each command the
//! id of the session's conversation and, in the Claude desktop app, the app's id for the session,
//! which are the same whichever of the session's agents runs it. The agent's own id only the fwd
//! plugin's stamp adds, with a copy of the other two as the stamp saw them. Here are those ids, the
//! issuer of the subject made of them, and the refusal of a command that carries the session's ids
//! without a stamp, where fwd cannot tell which of its agents runs it
//! (docs/design/agents-and-inbox.md, "An agent's identity").

use anyhow::{bail, Result};
use fwd_core::ops::ROLE_WORDS;
use fwd_core::subject::{self, Issuer, MAIN};

/// The issuer of the subjects of Claude Code's agents (`fwd_core::subject`), whose conversations
/// alone are recorded for the sessions they belong to (`fwd_core::session_key`).
pub static ISSUER: Issuer = Issuer::new("claude-code");

/// The variable a stamped command carries the id of the session's conversation in, which Claude
/// Code calls the session's id.
pub(super) const SESSION_VAR: &str = "FWD_CLAUDE_SESSION";

/// The variable a stamped command carries the agent's id in: a subagent's own, or [`MAIN`].
pub(super) const AGENT_VAR: &str = "FWD_CLAUDE_AGENT";

/// The variable a stamped command carries the Claude desktop app's id for the session in, where the
/// app hosts it: the stamp copies it from [`CLAUDE_CODE_HOST_SESSION_VAR`] in its own environment,
/// so that a stamped command carries the three ids its stamp saw together.
pub(super) const APP_SESSION_VAR: &str = "FWD_CLAUDE_APP_SESSION";

/// The variable Claude Code itself sets in every command it runs, stamped or not: the id of the
/// session's conversation, the same for a session's subagents.
const CLAUDE_CODE_SESSION_VAR: &str = "CLAUDE_CODE_SESSION_ID";

/// The variable Claude Code sets in every process of a session the Claude desktop app hosts, its
/// hooks and its commands, stamped or not: the app's id for the session (`local_<uuid>`), the same
/// across the session's conversations. An engine an agent starts from inside the session inherits
/// it, which is why the app's id is the key only where the app vouches for the conversation
/// (`fwd_core::session_key`).
const CLAUDE_CODE_HOST_SESSION_VAR: &str = "CLAUDE_CODE_HOST_SESSION_ID";

/// What a command carries of the Claude Code agent that runs it, from which its subject is found
/// against the graph (`fwd_core::session_key`): the id of the session's conversation, the agent's
/// id ([`MAIN`] for the session's own thread), and the Claude desktop app's id for the session
/// where the app hosts it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentIds {
    pub conversation: String,
    pub agent: String,
    pub app_session: Option<String>,
}

impl AgentIds {
    /// The ids of `agent` of the conversation `conversation`, refused for an id no subject can
    /// hold, with the app's id `app_session` where it is one ([`app_session`]).
    pub fn new(conversation: &str, agent: &str, app_session: Option<&str>) -> Result<AgentIds> {
        ISSUER.agent(conversation, agent)?;
        Ok(AgentIds {
            conversation: conversation.to_string(),
            agent: agent.to_string(),
            app_session: self::app_session(app_session).map(str::to_string),
        })
    }

    /// Whether the agent is the session's own thread, not a subagent.
    pub fn is_own_thread(&self) -> bool {
        self.agent == MAIN
    }
}

/// What Claude Code itself sets in every command a session runs, stamped or not, which names the
/// session and none of its agents: the id of its conversation, and the Claude desktop app's id for the
/// session where the app hosts it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionIds {
    pub conversation: String,
    pub app_session: Option<String>,
}

/// The Claude desktop app's id for a session, as an environment variable gives it: none for an
/// empty value or one `subject::valid_id` refuses, which no key can be, so that the session is
/// keyed by its conversation's id, as it is outside the app. The app's ids (`local_<uuid>`) are
/// valid.
pub fn app_session(value: Option<&str>) -> Option<&str> {
    value.filter(|id| subject::valid_id(id))
}

/// The value of the variable `name` in this process's environment.
fn var(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// The agent the fwd plugin stamped this command with, from this process's environment
/// ([`from_env`]).
pub fn stamped_here() -> Result<Option<AgentIds>> {
    from_env(var(SESSION_VAR).as_deref(), var(AGENT_VAR).as_deref(), var(APP_SESSION_VAR).as_deref())
}

/// The session this command runs in, stamped or not, from this process's environment
/// ([`session_from_env`]): none outside Claude Code.
pub fn session_ids_here() -> Option<SessionIds> {
    session_from_env(var(CLAUDE_CODE_SESSION_VAR).as_deref(), host_session_here().as_deref())
}

/// Whether this command runs in a Claude Code session: whether [`CLAUDE_CODE_SESSION_VAR`] holds
/// anything in this process's environment, an id or not, where [`session_ids_here`] reads which.
pub fn in_a_session() -> bool {
    std::env::var_os(CLAUDE_CODE_SESSION_VAR).is_some_and(|value| !value.is_empty())
}

/// What [`CLAUDE_CODE_HOST_SESSION_VAR`] holds in this process's environment, a hook's or a command's.
pub(super) fn host_session_here() -> Option<String> {
    var(CLAUDE_CODE_HOST_SESSION_VAR)
}

/// What a command's environment carries of the session it runs in, given the values of
/// [`CLAUDE_CODE_SESSION_VAR`] and [`CLAUDE_CODE_HOST_SESSION_VAR`]: none where the first is unset or
/// empty, whatever the second holds.
fn session_from_env(conversation: Option<&str>, app: Option<&str>) -> Option<SessionIds> {
    let conversation = conversation.filter(|s| !s.is_empty())?.to_string();
    Some(SessionIds { conversation, app_session: app_session(app).map(str::to_string) })
}

/// What a command's environment carries of the agent that runs it, given the values of
/// [`SESSION_VAR`], [`AGENT_VAR`] and [`APP_SESSION_VAR`] (an empty value counts as unset): none
/// when neither of the first two is set, whatever the third holds, and refused when only one is,
/// since the plugin's stamp always sets both, and no command should act as half an agent.
fn from_env(conversation: Option<&str>, agent: Option<&str>, app: Option<&str>) -> Result<Option<AgentIds>> {
    match (conversation.filter(|s| !s.is_empty()), agent.filter(|a| !a.is_empty())) {
        (None, None) => Ok(None),
        (Some(conversation), Some(agent)) => AgentIds::new(conversation, agent, app).map(Some),
        _ => bail!(
            "{SESSION_VAR} and {AGENT_VAR} name the Claude Code agent that runs a command, and the fwd plugin's stamp sets both: set both, or neither"
        ),
    }
}

/// The refusal of a command that writes or marks notifications, or that reads the inbox or the
/// tasks of the principal it acts as, in the Claude Code session `session`, when it carries no
/// agent's stamp and no `--as` typed on its command line (and for a read, no FWD_AS either), and
/// `bound` is a principal bound to one of the session's agents: fwd cannot tell which of them runs
/// it, and FWD_AS cannot tell it either, since every agent of the session inherits it; nor is it
/// the person's, since any of the session's agents may have run it (task JFASz_E2). The sentence
/// names both ways out: the plugin's stamp, and a typed `--as`, which no agent inherits
/// (docs/DECISIONS.md, D120).
pub fn unstamped(session: &str, bound: &str) -> String {
    format!(
        "this command runs in the Claude Code session {session}, whose agents act as themselves (@{bound} is bound to one of them), but it carries no agent's stamp, so fwd cannot tell which agent runs it, and FWD_AS cannot tell it either, since every agent of the session inherits it: run fwd on its own, which the fwd plugin stamps with the agent that runs it (a command made only of fwd, cd and the filters head, tail, grep, wc, jq, sort, uniq and cut reading fwd's output, with no `$` or backtick outside single quotes and no redirection but 2>&1 and /dev/null, in a call that does not ask to run outside the sandbox with dangerouslyDisableSandbox) and which acts as that agent once it has named itself (`fwd principal add <name> --role {ROLE_WORDS}`), or type `--as <name>` on the command, which acts as the principal it names"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_environment_names_an_agent_with_both_variables_or_none() {
        assert_eq!(from_env(None, None, None).unwrap(), None);
        assert_eq!(from_env(Some(""), Some(""), None).unwrap(), None, "empty counts as unset");
        let ids = from_env(Some("c1"), Some("main"), None).unwrap().expect("an agent");
        assert_eq!(ids, AgentIds { conversation: "c1".into(), agent: MAIN.into(), app_session: None });
        assert!(ids.is_own_thread());
        assert!(from_env(Some("c1"), None, None).is_err(), "half an agent is refused");
        assert!(from_env(None, Some("a1"), None).is_err());
        assert!(from_env(Some("c 1"), Some("a1"), None).is_err(), "an id no subject can hold is refused");
    }

    /// The app's id rides with an agent's ids, and alone names no agent: an unstamped command in
    /// the app carries it and is no agent's. One no key can be is no app's id.
    #[test]
    fn the_apps_id_names_no_agent_alone_and_none_that_no_key_can_be() {
        assert_eq!(from_env(None, None, Some("local_x")).unwrap(), None);
        let ids = from_env(Some("c1"), Some("a1"), Some("local_x")).unwrap().expect("an agent");
        assert_eq!(ids.app_session.as_deref(), Some("local_x"));
        assert!(!ids.is_own_thread());
        for not_a_key in ["", "local x", "local/x", "'; rm -rf ~"] {
            let ids = from_env(Some("c1"), Some("a1"), Some(not_a_key)).unwrap().expect("an agent");
            assert_eq!(ids.app_session, None, "{not_a_key:?}");
        }
    }

    /// A command in a session carries its conversation, with the app's id where that is one; the app's
    /// id alone names no session.
    #[test]
    fn the_environment_names_a_session_by_its_conversation() {
        assert_eq!(session_from_env(None, Some("local_x")), None);
        assert_eq!(session_from_env(Some(""), Some("local_x")), None, "empty counts as unset");
        let ids = |app: Option<&str>| SessionIds { conversation: "c1".into(), app_session: app.map(str::to_string) };
        assert_eq!(session_from_env(Some("c1"), Some("local_x")), Some(ids(Some("local_x"))));
        assert_eq!(session_from_env(Some("c1"), Some("local x")), Some(ids(None)));
    }

    /// The refusal of an unstamped command says what the session's agents run instead, and why
    /// FWD_AS does not do.
    #[test]
    fn the_refusal_of_an_unstamped_command_says_to_run_fwd_on_its_own() {
        let refusal = unstamped("s1", "claude");
        let start = "this command runs in the Claude Code session s1, whose agents act as themselves (@claude is bound to one of them), but it carries no agent's stamp";
        assert!(refusal.starts_with(start) && refusal.contains("run fwd on its own"), "{refusal}");
        assert!(refusal.contains("FWD_AS cannot tell it either"), "{refusal}");
    }
}
