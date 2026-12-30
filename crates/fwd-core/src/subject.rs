//! Which Claude Code agent runs a command, its subject, so that what an agent writes is attributed
//! to that agent and not to its lead, the person or an agent before it (Daniel, 2026-09-29:
//! "ideally there would be one user per agent, and each agent would name itself";
//! docs/DECISIONS.md, D112 and D118; docs/design/agents-and-inbox.md, "An agent's identity"). The
//! fwd plugin's hook (integrations/claude-code) puts into each command it stamps the id of the
//! session's conversation, the agent's id and, where the Claude desktop app hosts the session, the
//! app's id for it, as [`SESSION_VAR`], [`AGENT_VAR`] and [`APP_SESSION_VAR`] ([`AgentIds`]). The
//! subject is `claude-code:<key>/<agent>`, where the key is the principal session's: the app's id
//! where the app vouches for the conversation, which stays the same as the person rewinds or clears
//! the conversation, and otherwise the conversation's id (docs/DECISIONS.md, D276, D277 and D278;
//! `crate::session_key` finds it).
//!
//! A Codex thread that calls the daemon's MCP endpoint is a subject too, `codex:<session>/<thread>`
//! ([`codex`]): the ids Codex attaches to each tool call the model makes (the thread's own id, and
//! the id of the session tree it belongs to, which a subagent shares with the thread that spawned it
//! and a fork does not), which the daemon reads at the transport boundary, never from the model's
//! arguments (crates/fwd/src/mcp.rs). Local metadata is attribution under local trust, not a
//! security boundary.
//!
//! Whom a command that carries a subject acts as is `acting`'s, with the refusals.

mod acting;

pub(crate) use acting::wrote_last_first;
pub use acting::{caller, caller_bound, principal_among, principal_of, unnamed, unstamped};

use crate::model::PrincipalView;
use crate::query::with_strings;
use ankurah::ankql::ast::{Parsed, Selection};
use anyhow::{bail, Result};

/// The variable a stamped command carries the id of the session's conversation in, which Claude
/// Code calls the session's id.
pub const SESSION_VAR: &str = "FWD_CLAUDE_SESSION";

/// The variable a stamped command carries the agent's id in: a subagent's own, or [`MAIN`].
pub const AGENT_VAR: &str = "FWD_CLAUDE_AGENT";

/// The variable a stamped command carries the Claude desktop app's id for the session in, where the
/// app hosts it: the stamp copies it from [`CLAUDE_CODE_HOST_SESSION_VAR`] in its own environment,
/// so that a stamped command carries the three ids its stamp saw together.
pub const APP_SESSION_VAR: &str = "FWD_CLAUDE_APP_SESSION";

/// What [`AGENT_VAR`] holds for the session's own thread, to which Claude Code gives no agent id.
pub const MAIN: &str = "main";

/// The variable Claude Code itself sets in every command it runs, stamped or not: the id of the
/// session's conversation, the same for a session's subagents.
pub const CLAUDE_CODE_SESSION_VAR: &str = "CLAUDE_CODE_SESSION_ID";

/// The variable Claude Code sets in every process of a session the Claude desktop app hosts, its
/// hooks and its commands, stamped or not: the app's id for the session (`local_<uuid>`), the same
/// across the session's conversations. An engine an agent starts from inside the session inherits
/// it, which is why the app's id is the key only where the app vouches for the conversation
/// (`crate::session_key`).
pub const CLAUDE_CODE_HOST_SESSION_VAR: &str = "CLAUDE_CODE_HOST_SESSION_ID";

/// What every subject of a Claude Code agent starts with.
const CLAUDE_CODE: &str = "claude-code:";

/// What every subject of a Codex thread starts with.
const CODEX: &str = "codex:";

/// Whether `id` is an id the stamp may carry and a subject hold: 1 to 128 letters, digits, `.`,
/// `_` and `-`, which a command can quote without escaping and a subject can be split at `/` again.
/// Claude Code's session ids are UUIDs and its agent ids hex, so every real one is.
pub fn valid_id(id: &str) -> bool {
    (1..=128).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// The subject of a command that `agent` (a subagent's id, or [`MAIN`]) of the Claude Code session
/// whose key is `session` runs, refused for an id [`valid_id`] refuses.
pub fn claude_code(session: &str, agent: &str) -> Result<String> {
    for (what, id) in [("session", session), ("agent", agent)] {
        if !valid_id(id) {
            bail!(
                "`{id}` is not a Claude Code {what} id: an id is 1 to 128 letters, digits, `.`, `_` and `-`, as the fwd plugin's stamp writes it"
            );
        }
    }
    Ok(format!("{CLAUDE_CODE}{session}/{agent}"))
}

/// The subject of the Codex thread `thread`, of the session tree `session` (the id of the thread at
/// its root, which is `thread` itself for a thread that no other spawned), refused for an id
/// [`valid_id`] refuses. Codex's ids are UUIDs, so every real one is valid.
pub fn codex(session: &str, thread: &str) -> Result<String> {
    for (what, id) in [("session", session), ("thread", thread)] {
        if !valid_id(id) {
            bail!("`{id}` is not a Codex {what} id: an id is 1 to 128 letters, digits, `.`, `_` and `-`");
        }
    }
    Ok(format!("{CODEX}{session}/{thread}"))
}

/// The session and the agent or thread a subject names, and which harness, when it is a Claude
/// Code agent's or a Codex thread's.
fn parts(subject: &str) -> Option<(&'static str, &str, &str)> {
    let (harness, rest) = match (subject.strip_prefix(CLAUDE_CODE), subject.strip_prefix(CODEX)) {
        (Some(rest), _) => ("Claude Code", rest),
        (_, Some(rest)) => ("Codex", rest),
        _ => return None,
    };
    let (session, agent) = rest.split_once('/')?;
    Some((harness, session, agent))
}

/// A subject as the sentences name it: `the Claude Code agent claude-code:<key>/<agent>`, or `the
/// Codex thread codex:<session>/<thread>`.
pub fn words(subject: &str) -> String {
    match parts(subject) {
        Some(("Codex", ..)) => format!("the Codex thread {subject}"),
        _ => format!("the Claude Code agent {subject}"),
    }
}

/// The session of a subject as the sentences name it: `the Claude Code session <id>`, or `the
/// Codex session <id>`.
pub fn session_words(subject: &str) -> String {
    match parts(subject) {
        Some((harness, session, _)) => format!("the {harness} session {session}"),
        None => format!("the session of {subject}"),
    }
}

/// What a command carries of the Claude Code agent that runs it, from which its subject is found
/// against the graph (`crate::session_key`): the id of the session's conversation, the agent's id
/// ([`MAIN`] for the session's own thread), and the Claude desktop app's id for the session where
/// the app hosts it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentIds {
    pub conversation: String,
    pub agent: String,
    pub app_session: Option<String>,
}

impl AgentIds {
    /// The ids of `agent` of the conversation `conversation`, refused for an id [`valid_id`]
    /// refuses, with the app's id `app_session` where it is one ([`app_session`]).
    pub fn new(conversation: &str, agent: &str, app_session: Option<&str>) -> Result<AgentIds> {
        claude_code(conversation, agent)?;
        Ok(AgentIds {
            conversation: conversation.to_string(),
            agent: agent.to_string(),
            app_session: self::app_session(app_session).map(str::to_string),
        })
    }

    /// Whether the agent is the session's own thread, not a subagent.
    pub fn is_main_thread(&self) -> bool {
        self.agent == MAIN
    }
}

/// The Claude desktop app's id for a session, as an environment variable gives it: none for an
/// empty value or one [`valid_id`] refuses, which no key can be, so that the session is keyed by
/// its conversation's id, as it is outside the app. The app's ids (`local_<uuid>`) are valid.
pub fn app_session(value: Option<&str>) -> Option<&str> {
    value.filter(|id| valid_id(id))
}

/// What a command's environment carries of the agent that runs it, given the values of
/// [`SESSION_VAR`], [`AGENT_VAR`] and [`APP_SESSION_VAR`] (an empty value counts as unset): none
/// when neither of the first two is set, whatever the third holds, and refused when only one is,
/// since the plugin's stamp always sets both, and no command should act as half an agent.
pub fn from_env(conversation: Option<&str>, agent: Option<&str>, app: Option<&str>) -> Result<Option<AgentIds>> {
    match (conversation.filter(|s| !s.is_empty()), agent.filter(|a| !a.is_empty())) {
        (None, None) => Ok(None),
        (Some(conversation), Some(agent)) => AgentIds::new(conversation, agent, app).map(Some),
        _ => bail!(
            "{SESSION_VAR} and {AGENT_VAR} name the Claude Code agent that runs a command, and the fwd plugin's stamp sets both: set both, or neither"
        ),
    }
}

/// The subject of the agent `subject` names, of a Claude Code session, under `id`, its session's
/// key: what the move to the key binds a principal to, so that the principal stays the same agent's
/// as the session is keyed by the app's id (`crate::session_key`). None for a subject of no
/// Claude Code agent; refused for an id [`valid_id`] refuses.
pub fn same_agent_under(subject: &str, id: &str) -> Result<Option<String>> {
    match parts(subject) {
        Some(("Claude Code", _, agent)) => claude_code(id, agent).map(Some),
        _ => Ok(None),
    }
}

/// The agent a subject of a Claude Code agent names: a subagent's id, or [`MAIN`]; none for any
/// other subject.
pub fn agent_of(subject: &str) -> Option<&str> {
    match parts(subject) {
        Some(("Claude Code", _, agent)) => Some(agent),
        _ => None,
    }
}

/// The session a subject names, when it is a Claude Code agent's or a Codex thread's.
pub fn session_of(subject: &str) -> Option<&str> {
    parts(subject).map(|(_, session, _)| session)
}

/// Whether two subjects are agents of the same session of the same harness: a Codex session's id
/// is never taken for a Claude Code session's.
pub fn same_session(a: &str, b: &str) -> bool {
    match (parts(a), parts(b)) {
        (Some((ha, sa, _)), Some((hb, sb, _))) => ha == hb && sa == sb,
        _ => false,
    }
}

/// Whether a subject is a session's own thread, and not a subagent: a Claude Code session's
/// ([`MAIN`]), or a Codex thread at the root of its session tree, whose id is the session's.
pub fn is_main_thread(subject: &str) -> bool {
    match parts(subject) {
        Some(("Codex", session, thread)) => session == thread,
        Some((_, _, agent)) => agent == MAIN,
        None => false,
    }
}

/// The principals of `principals` bound to `subject`.
pub fn bound_to<'a>(principals: &'a [PrincipalView], subject: &str) -> Vec<&'a PrincipalView> {
    principals.iter().filter(|p| p.subject().ok().flatten().as_deref() == Some(subject)).collect()
}

/// The principals of `principals` bound to an agent of the Claude Code session whose key is
/// `session`, its own thread's or a subagent's.
pub fn of_session<'a>(principals: &'a [PrincipalView], session: &str) -> Vec<&'a PrincipalView> {
    principals
        .iter()
        .filter(|p| {
            p.subject().ok().flatten().is_some_and(|s| s.starts_with(CLAUDE_CODE) && session_of(&s) == Some(session))
        })
        .collect()
}

/// A selection of the principals bound to an agent of the Claude Code session whose key is
/// `session`, as [`of_session`] finds them among a list: every subject that starts with the
/// session's, as one range of the text the store compares by its bytes, the subjects
/// `claude-code:<session>/` up to, not including, `claude-code:<session>0`, `0` being the character
/// after `/`. What a view of the session listens to for an agent of it naming itself, retiring or
/// being renamed (`live_read`), rather than to every principal, which every write changes as it
/// stamps its author.
pub fn of_session_selection(session: &str) -> Result<Selection<Parsed>> {
    let from = format!("{CLAUDE_CODE}{session}/");
    let before = format!("{CLAUDE_CODE}{session}0");
    with_strings("subject >= ? AND subject < ?", &[&from, &before])
}

/// The principals of `principals` bound to an agent of the session `subject` is an agent of, its
/// own thread's or a subagent's, of either harness ([`same_session`]).
pub fn of_same_session<'a>(principals: &'a [PrincipalView], subject: &str) -> Vec<&'a PrincipalView> {
    principals.iter().filter(|p| p.subject().ok().flatten().is_some_and(|s| same_session(&s, subject))).collect()
}

/// `principals` by name, then by id, so that the order is the same in whatever order they are read:
/// the order in which a session's principals of one project stand wherever they are listed, and in
/// which those not retired move between its keys (`crate::session_key`).
pub(crate) fn by_name<'a>(principals: impl IntoIterator<Item = &'a PrincipalView>) -> Vec<&'a PrincipalView> {
    let mut principals: Vec<_> = principals.into_iter().collect();
    principals.sort_by_key(|p| (p.handle().ok(), p.id()));
    principals
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_subject_names_the_session_and_the_agent_and_only_real_ids() {
        assert_eq!(claude_code("56693b92-71ca", "a7b8a42").unwrap(), "claude-code:56693b92-71ca/a7b8a42");
        assert_eq!(claude_code("s1", MAIN).unwrap(), "claude-code:s1/main");
        assert!(claude_code("s1", "a/b").is_err(), "a slash would split the subject elsewhere");
        assert!(claude_code("s 1", "a").is_err());
        assert!(claude_code("", "a").is_err());
        assert!(claude_code("s1", "'; rm -rf ~").is_err());
        assert_eq!(session_of("claude-code:s1/a1"), Some("s1"));
        assert_eq!(session_of("github:1234"), None);
        assert!(is_main_thread("claude-code:s1/main"));
        assert!(!is_main_thread("claude-code:s1/a1"));
        assert!(!is_main_thread("github:main"));
    }

    #[test]
    fn a_codex_subject_names_its_session_tree_and_thread_and_is_another_harness_session() {
        assert_eq!(codex("t-root", "t-root").unwrap(), "codex:t-root/t-root");
        assert!(codex("s", "a/b").is_err());
        assert!(codex("", "t").is_err());
        assert_eq!(session_of("codex:s1/t2"), Some("s1"));
        assert!(is_main_thread("codex:s1/s1"), "a thread at the root of its session tree is its own");
        assert!(!is_main_thread("codex:s1/t2"), "a subagent shares its session with the thread that spawned it");
        assert!(same_session("codex:s1/s1", "codex:s1/t2"));
        assert!(!same_session("codex:s1/s1", "claude-code:s1/main"), "the harnesses' sessions are apart");
        assert_eq!(words("codex:s1/t2"), "the Codex thread codex:s1/t2");
        assert_eq!(words("claude-code:s1/main"), "the Claude Code agent claude-code:s1/main");
        assert_eq!(session_words("codex:s1/t2"), "the Codex session s1");
    }

    #[test]
    fn the_environment_names_an_agent_with_both_variables_or_none() {
        assert_eq!(from_env(None, None, None).unwrap(), None);
        assert_eq!(from_env(Some(""), Some(""), None).unwrap(), None, "empty counts as unset");
        let ids = from_env(Some("c1"), Some("main"), None).unwrap().expect("an agent");
        assert_eq!(ids, AgentIds { conversation: "c1".into(), agent: MAIN.into(), app_session: None });
        assert!(ids.is_main_thread());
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
        assert!(!ids.is_main_thread());
        for not_a_key in ["", "local x", "local/x", "'; rm -rf ~"] {
            let ids = from_env(Some("c1"), Some("a1"), Some(not_a_key)).unwrap().expect("an agent");
            assert_eq!(ids.app_session, None, "{not_a_key:?}");
        }
    }

    #[test]
    fn a_subject_under_a_key_keeps_its_agent_and_a_codex_one_has_none() {
        let under = |subject, id| same_agent_under(subject, id).unwrap();
        assert_eq!(under("claude-code:c1/main", "local_x").as_deref(), Some("claude-code:local_x/main"));
        assert_eq!(under("claude-code:c1/a7b8", "local_x").as_deref(), Some("claude-code:local_x/a7b8"));
        assert_eq!(under("codex:s1/t1", "local_x"), None);
        assert_eq!(under("github:1", "local_x"), None);
        assert!(same_agent_under("claude-code:c1/main", "local x").is_err(), "no subject holds that id");
    }
}
