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

use crate::model::*;
use crate::project_graph::ProjectGraph;
use crate::query::with_strings;
use crate::{naming, ops};
use ankurah::ankql::ast::{Parsed, Selection};
use ankurah::EntityId;
use anyhow::{bail, Result};
use std::cmp::Reverse;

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

/// The principal of the project bound to `subject`, as whom a command that carries the subject
/// acts: none while the agent has not named itself, else the one bound to it, retired or not.
/// Several can be bound to one subject: two `fwd principal add`s of one agent at once bind two, and
/// the move to a session's key binds a principal beside a retired one (`crate::session_key`). Of
/// several, the command acts as:
///
/// - the one that is not retired, where exactly one is;
/// - the one that wrote last, where every one is retired (`wrote_last_first` says why);
/// - none of them, where two or more are not retired: fwd does not guess which the agent is, and
///   refuses the command, listing the ones that are not retired by id. Every command that carries
///   the subject is refused so before it runs, `fwd principal retire` among them, so it takes one
///   that does not carry it to retire all but one of them (`fwd principal retire <id>`), and the
///   refusal says whose: the person's, another agent's, or one a Claude Code agent runs itself
///   that the plugin did not stamp, with `--as` naming the one it is.
pub async fn principal_of(graph: &ProjectGraph, subject: &str) -> Result<Option<PrincipalView>> {
    principal_among(&ops::principals(graph).await?, subject)
}

/// The principal of `principals`, those of one project, bound to `subject`, as [`principal_of`]
/// reads it, for a reader that holds them already: the one bound to it; of several, the one that is
/// not retired, or the one that wrote last where every one is retired; and refused where two or
/// more are not retired.
pub fn principal_among(principals: &[PrincipalView], subject: &str) -> Result<Option<PrincipalView>> {
    let bound = bound_to(principals, subject);
    let active: Vec<&PrincipalView> = bound.iter().copied().filter(|p| p.active().unwrap_or(false)).collect();
    let one = match (bound.as_slice(), active.as_slice()) {
        // The one principal bound to the subject, retired or not, and of several the one that is
        // not retired. Neither answer turns on when a principal last wrote, so that is not read.
        ([one], _) | (_, [one]) => Some(*one),
        // No principal that is not retired is bound to the subject, and not one retired principal
        // alone. Where none at all is bound, the agent has not named itself. Where several retired
        // principals are bound, the agent still has to be named, and to be able to come back, so
        // the command acts as one of them: refusing it, as two that are not retired are refused,
        // would refuse the agent every command, `fwd principal add` among them, with no principal
        // left to retire. It acts as the first of them in the order of [`wrote_last_first`], the
        // one that wrote last. A retired principal writes nothing, so the choice attributes
        // nothing: it decides whose name `fwd whoami` gives the agent, whose inbox and tasks the
        // agent's reads show, and which principal `fwd principal add <its name>`, run as it, brings
        // back. The others stay bound and count for nothing, as a retired principal left under an
        // earlier conversation of the session does (`crate::session_key`).
        (retired, []) => wrote_last_first(retired.iter().copied())?.first().copied(),
        (_, not_retired) => bail!(refusal_of_several_not_retired(subject, not_retired)),
    };
    Ok(one.cloned())
}

/// The refusal of a command that carries `subject` while `not_retired`, two or more principals of
/// the project that are not retired, are bound to it, so that fwd would have to guess which of them
/// the agent is. It lists them, and says who retires all but one, since no command that carries
/// the subject can: each is refused so before it runs, `fwd principal retire` among them. The
/// person can, and another agent; a Claude Code agent can itself, in a command the plugin does not
/// stamp, with `--as` naming the one it is, since a typed `--as` writes in a session whose agents
/// are bound (docs/DECISIONS.md, D120). The command the sentence gives the agent starts with
/// `env`, which the plugin's hook leaves alone (crates/fwd/src/claude_code.rs, `stampable`): the
/// same command without it is stamped, carries the subject, and is refused in its turn.
fn refusal_of_several_not_retired(subject: &str, not_retired: &[&PrincipalView]) -> String {
    let mut listed: Vec<String> = not_retired
        .iter()
        .map(|p| format!("{} ({})", p.id().to_base64().chars().take(8).collect::<String>(), naming::what(p)))
        .collect();
    listed.sort();
    let itself = match parts(subject) {
        Some(("Claude Code", ..)) => ", or the agent itself does in a command the fwd plugin does not stamp, as one that starts with `env` is not, with `--as` naming the one it is (`env fwd --as <its id> principal retire <the other's id>`)",
        _ => "",
    };
    format!(
        "{} principals of this project that are not retired are bound to {}, and a command acts as one, so each of its commands is refused, `fwd principal retire` too, until all but one of them are retired: the person or another agent retires the ones it is not (`fwd principal retire <id>`){itself}: {}",
        not_retired.len(),
        words(subject),
        listed.join(", ")
    )
}

/// `principals` by name, then by id, so that the order is the same in whatever order they are read:
/// the order in which a session's principals of one project stand wherever they are listed, and in
/// which those not retired move between its keys (`crate::session_key`).
pub(crate) fn by_name<'a>(principals: impl IntoIterator<Item = &'a PrincipalView>) -> Vec<&'a PrincipalView> {
    let mut principals: Vec<_> = principals.into_iter().collect();
    principals.sort_by_key(|p| (p.handle().ok(), p.id()));
    principals
}

/// `retired`, retired principals, the one that wrote last first: the order that says which of
/// several retired principals bound to one subject the agent is. Nothing recorded says which, so
/// the order is a choice: the one that wrote last is the principal the agent last wrote as. One
/// that never wrote counts lowest, and of two that wrote at the same moment the one with the
/// greater id comes first, so that the order is the same in whatever order the principals are
/// read. A command that carries the subject acts as the first ([`principal_among`]), and of
/// several bound to one subject a move between a session's key and one of its conversations takes
/// the first (`crate::session_key`), so that the one that moves is the one the agent acts as.
pub(crate) fn wrote_last_first<'a>(
    retired: impl IntoIterator<Item = &'a PrincipalView>,
) -> Result<Vec<&'a PrincipalView>> {
    let mut last_writes = Vec::new();
    for p in retired {
        last_writes.push(((p.last_active()?, p.id()), p));
    }
    last_writes.sort_by_key(|(last_write, _)| Reverse(*last_write));
    Ok(last_writes.into_iter().map(|(_, p)| p).collect())
}

/// Whom a command that carries `subject` acts as, given the `--as` typed on its command line, when
/// one was (`FWD_AS` is not read where a subject is, since a settings file's `env` block reaches
/// every agent of the session): the principal bound to the subject, and none while the agent has
/// not named itself. A typed `--as` must name that principal, since an agent acts only as itself;
/// one that names another principal, or any `--as` while the agent has not named itself, is refused
/// with the sentence saying so. `fwd principal bind` reads its `--as` itself.
pub async fn caller(graph: &ProjectGraph, subject: &str, typed_as: Option<&str>) -> Result<Option<EntityId>> {
    caller_bound(graph, principal_of(graph, subject).await?, subject, typed_as).await
}

/// Whom a command that carries `subject` acts as, as [`caller`] finds it, given `bound`, the
/// principal bound to the subject ([`principal_of`]), for a reader that read it already.
pub async fn caller_bound(
    graph: &ProjectGraph,
    bound: Option<PrincipalView>,
    subject: &str,
    typed_as: Option<&str>,
) -> Result<Option<EntityId>> {
    if let Some(typed) = typed_as {
        let named = naming::principal_named(graph, naming::bare(typed), None).await?;
        match (&bound, named) {
            (Some(b), Some(n)) if n.id() == b.id() => {}
            (Some(b), _) => bail!(
                "`--as {typed}` asks to act as another principal, but this command runs as {}, whose principal is @{}, and an agent acts only as itself: leave `--as` off",
                words(subject),
                b.handle()?
            ),
            (None, _) => bail!(
                "this command runs as {}, which has not named itself in this project, and an agent acts only as itself, so `--as {typed}` is refused: {}",
                words(subject),
                how_to_name_itself()
            ),
        }
    }
    Ok(bound.map(|p| p.id()))
}

/// How an agent that has not named itself does, for the sentences that refuse it.
fn how_to_name_itself() -> String {
    format!(
        "name yourself and select your role, `fwd principal add <name> --role {}`, with a name no other principal of this project has (`fwd principal list --all`); or take over, once, a principal from before the fwd plugin that no agent is bound to: `fwd --as <its name> principal bind <its name>`",
        ops::ROLE_WORDS
    )
}

/// The refusal of a command that writes, or that reads or marks the caller's own inbox or reads its
/// own tasks, from the Claude Code agent `subject` while no principal of the project is bound to it.
pub fn unnamed(subject: &str) -> String {
    format!(
        "this command runs as {}, which has not named itself in this project, and an agent writes, and reads its own inbox and its own tasks, only as itself: {}",
        words(subject),
        how_to_name_itself()
    )
}

/// The refusal of a command that writes or marks notifications, or that reads the inbox or the
/// tasks of the principal it acts as, in the Claude Code session `session`, when it carries no
/// agent's stamp and no `--as` typed on its command line (and for a read, no FWD_AS either), and
/// `bound` is a principal bound to one of the session's agents: fwd cannot tell which of them runs
/// it, and FWD_AS cannot tell it either, since every agent of the session inherits it; nor is it the
/// person's, since any of the session's agents may have run it (task JFASz_E2). The sentence names
/// both ways out: the plugin's stamp, and a typed `--as`, which no agent inherits
/// (docs/DECISIONS.md, D120).
pub fn unstamped(session: &str, bound: &str) -> String {
    format!(
        "this command runs in the Claude Code session {session}, whose agents act as themselves (@{bound} is bound to one of them), but it carries no agent's stamp, so fwd cannot tell which agent runs it, and FWD_AS cannot tell it either, since every agent of the session inherits it: run fwd on its own, which the fwd plugin stamps with the agent that runs it (a command made only of fwd, cd and the filters head, tail, grep, wc, jq, sort, uniq and cut reading fwd's output, with no `$` or backtick outside single quotes and no redirection but 2>&1 and /dev/null, in a call that does not ask to run outside the sandbox with dangerouslyDisableSandbox) and which acts as that agent once it has named itself (`fwd principal add <name> --role {}`), or type `--as <name>` on the command, which acts as the principal it names",
        ops::ROLE_WORDS
    )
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
