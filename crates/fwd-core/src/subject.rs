//! An agent by the one text that names it, its subject, so that what an agent writes is attributed
//! to that agent and not to its lead, the person or an agent before it (docs/DECISIONS.md, D112 and
//! D118; docs/design/agents-and-inbox.md, "An agent's identity").
//!
//! A subject is `<issuer>:<key>/<agent>`. The text before the slash is the id of the agent's
//! session: its issuer and its key, the key of the principal session the agent runs in, which stays
//! the same as long as the agent's identity should (docs/DECISIONS.md, D276, D277 and D278;
//! `crate::session_key`). The text after it is the agent's id in that session, [`MAIN`] or the key
//! again for the session's own thread. An issuer is the word in front of a stored subject, which
//! the recognizer of the harness the agent runs in gives. An agent is found, followed and held to
//! the rules by comparing two issuers, whatever their words, so that an agent of a harness no code
//! here has heard of is treated as any other: what differs by harness is known where the command
//! line matches an agent to its principal and session, and the stored text is an opaque label, whose
//! agent need not register (docs/DECISIONS.md, D306 and D307). Two issuers are known here by their
//! words: Claude Code's, behind the constructor of its subjects ([`claude_code`]), and Codex's,
//! behind the constructor of its own ([`codex`]) and the one question whether a subject is a Codex
//! thread's ([`is_codex_thread`]). No other module of fwd-core reads an issuer's word, and an
//! [`Issuer`] gives it to none.
//!
//! A stored subject is read as leniently as it can be ([`Agent::read`]), and made by one constructor
//! that checks each part ([`Issuer::agent`]), so that a principal bound to a subject no constructor
//! makes is still found by its session. Local ids are attribution under local trust, not a security
//! boundary.
//!
//! What a person names a session by, and what a reader that follows it listens to, is
//! `session_name`'s; whom a command that carries a subject acts as is `acting`'s, with the refusals.

mod acting;
mod session_name;

pub(crate) use acting::wrote_last_first;
pub use acting::{caller, caller_bound, principal_among, principal_of, unnamed, unstamped, SeveralNotRetired};
pub use session_name::{NamedSession, SessionFound, SessionName, SessionSubjects};

use crate::model::PrincipalView;
use ankurah::property::PropertyAccessError;
use anyhow::{bail, Result};
use std::borrow::Cow;
use std::fmt;

/// The id of a session's own thread, as a recognizer gives it where the harness gives the thread
/// none.
pub const MAIN: &str = "main";

/// The variable a stamped command carries the id of the session's conversation in, which Claude
/// Code calls the session's id.
pub const SESSION_VAR: &str = "FWD_CLAUDE_SESSION";

/// The variable a stamped command carries the agent's id in: a subagent's own, or [`MAIN`].
pub const AGENT_VAR: &str = "FWD_CLAUDE_AGENT";

/// The variable a stamped command carries the Claude desktop app's id for the session in, where the
/// app hosts it: the stamp copies it from [`CLAUDE_CODE_HOST_SESSION_VAR`] in its own environment,
/// so that a stamped command carries the three ids its stamp saw together.
pub const APP_SESSION_VAR: &str = "FWD_CLAUDE_APP_SESSION";

/// The variable Claude Code itself sets in every command it runs, stamped or not: the id of the
/// session's conversation, the same for a session's subagents.
pub const CLAUDE_CODE_SESSION_VAR: &str = "CLAUDE_CODE_SESSION_ID";

/// The variable Claude Code sets in every process of a session the Claude desktop app hosts, its
/// hooks and its commands, stamped or not: the app's id for the session (`local_<uuid>`), the same
/// across the session's conversations. An engine an agent starts from inside the session inherits
/// it, which is why the app's id is the key only where the app vouches for the conversation
/// (`crate::session_key`).
pub const CLAUDE_CODE_HOST_SESSION_VAR: &str = "CLAUDE_CODE_HOST_SESSION_ID";

/// Whether `id` can be a part of a subject: 1 to 128 letters, digits, `.`, `_` and `-`, which a
/// command can quote without escaping and a subject can be split at `:` and `/` again.
pub fn valid_id(id: &str) -> bool {
    (1..=128).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// The parts of the subject of an agent, `<issuer>:<key>/<agent>`: the text before the first colon,
/// the text from there to the first slash, and the rest, whether or not each is an id. None for a
/// text with no slash, or with its first slash before its first colon, which is no agent's subject.
fn parts(subject: &str) -> Option<(&str, &str, &str)> {
    let (session, agent) = subject.split_once('/')?;
    let (issuer, key) = session.split_once(':')?;
    Some((issuer, key, agent))
}

/// The word in front of a subject, which the recognizer of a harness gives and no other module
/// reads: what is offered here compares two issuers, or makes from one the sessions and the agents
/// it is in front of.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Issuer(Cow<'static, str>);

impl Issuer {
    /// The issuer whose word is `word`, as its recognizer names it.
    pub const fn new(word: &'static str) -> Issuer {
        Issuer(Cow::Borrowed(word))
    }

    fn read(word: &str) -> Issuer {
        Issuer(Cow::Owned(word.to_string()))
    }

    /// This issuer's session whose key is `key`, to compare subjects with; making a subject checks
    /// its parts ([`Issuer::agent`]).
    pub fn session(&self, key: &str) -> Session {
        Session { issuer: self.clone(), key: key.to_string() }
    }

    /// The agent `id` of this issuer's session whose key is `key`: the one constructor of a subject,
    /// refused where a part is none [`valid_id`] accepts.
    pub fn agent(&self, key: &str, id: &str) -> Result<Agent> {
        for (what, part) in [("an issuer", &*self.0), ("a session's key", key), ("an agent's id", id)] {
            if !valid_id(part) {
                bail!("`{part}` is not {what}: an id is 1 to 128 letters, digits, `.`, `_` and `-`");
            }
        }
        Ok(Agent { session: self.session(key), id: id.to_string() })
    }

    /// Whether `subject` is one of an agent of this issuer's.
    pub fn issued(&self, subject: &str) -> bool {
        parts(subject).is_some_and(|(issuer, ..)| issuer == self.0)
    }
}

/// A session, as the subjects of its agents name it. Displayed, it is its full id,
/// `<issuer>:<key>`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Session {
    issuer: Issuer,
    key: String,
}

impl fmt::Display for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.issuer.0, self.key)
    }
}

impl Session {
    pub fn issuer(&self) -> &Issuer {
        &self.issuer
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    /// Whether `subject` is one of an agent of this session, its own thread or a subagent.
    pub fn includes(&self, subject: &str) -> bool {
        parts(subject).is_some_and(|(issuer, key, _)| issuer == self.issuer.0 && key == self.key)
    }

    /// Whether `principal` is bound to an agent of this session; an error where its subject cannot
    /// be read, for a reader that must not take such a principal for none of the session's.
    pub fn binds(&self, principal: &PrincipalView) -> Result<bool, PropertyAccessError> {
        Ok(principal.subject()?.is_some_and(|subject| self.includes(&subject)))
    }

    /// The principals of `principals` bound to an agent of this session, less any whose subject
    /// cannot be read.
    pub fn principals<'a>(&self, principals: &'a [PrincipalView]) -> Vec<&'a PrincipalView> {
        principals.iter().filter(|p| self.binds(p).unwrap_or(false)).collect()
    }
}

/// An agent, by its subject: its session, and its id in it. Displayed, it is its subject.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agent {
    session: Session,
    id: String,
}

impl fmt::Display for Agent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.session, self.id)
    }
}

impl Agent {
    /// The agent the stored text `subject` names, whether or not each of its parts is an id; none
    /// where it is no agent's subject, as a person's account elsewhere (`github:1234`) is not.
    pub fn read(subject: &str) -> Option<Agent> {
        let (issuer, key, id) = parts(subject)?;
        Some(Agent { session: Issuer::read(issuer).session(key), id: id.to_string() })
    }

    pub fn session(&self) -> &Session {
        &self.session
    }

    /// Its id in its session.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Whether it is its session's own thread, not a subagent. A stored subject spells the own
    /// thread [`MAIN`] or by its session's key again, and both are read whatever the issuer.
    pub fn is_own_thread(&self) -> bool {
        self.id == MAIN || self.id == self.session.key
    }

    /// Whether `other` is this agent: of the same session, with the same id or each its own thread,
    /// so that the two spellings of an own thread are one agent's. The view of a session groups by
    /// it; whom a command acts as is found by the exact subject instead ([`bound_to`]).
    pub fn is_same(&self, other: &Agent) -> bool {
        self.session == other.session && (self.id == other.id || self.is_own_thread() && other.is_own_thread())
    }

    /// Whether `other` has this agent's id in another session of the same issuer. Where a harness
    /// gives each agent an id that no other session's agent has, the two are one agent, seen under
    /// two sessions. For the id [`MAIN`] it tells nothing of the agent, since that is the same id in
    /// every session.
    pub fn has_its_id_in_another_session(&self, other: &Agent) -> bool {
        self.id == other.id && self.session.issuer == other.session.issuer && self.session.key != other.session.key
    }

    /// The same agent under `key`, another key of its session, as a move binds a principal to it
    /// (`crate::session_key`); refused where `key` is no id. None where it would name another agent
    /// than this one: for an own thread spelled by its session's key, which under another key would
    /// be a subagent, and for a subagent whose id is `key`, which would be the own thread. An own
    /// thread whose id is [`MAIN`] has one under any key.
    pub fn under(&self, key: &str) -> Result<Option<Agent>> {
        if self.id != MAIN && (self.is_own_thread() || self.id == key) {
            return Ok(None);
        }
        self.session.issuer.agent(key, &self.id).map(Some)
    }
}

/// A subject as the sentences name it: `the agent <subject>`.
pub fn words(subject: &str) -> String {
    format!("the agent {subject}")
}

/// The principals of `principals` bound to `subject`.
pub fn bound_to<'a>(principals: &'a [PrincipalView], subject: &str) -> Vec<&'a PrincipalView> {
    principals.iter().filter(|p| p.subject().ok().flatten().as_deref() == Some(subject)).collect()
}

/// `principals` by name, then by id, so that the order is the same in whatever order they are read:
/// the order in which a session's principals of one project stand wherever they are listed, and in
/// which those not retired move between its keys (`crate::session_key`).
pub(crate) fn by_name<'a>(principals: impl IntoIterator<Item = &'a PrincipalView>) -> Vec<&'a PrincipalView> {
    let mut principals: Vec<_> = principals.into_iter().collect();
    principals.sort_by_key(|p| (p.handle().ok(), p.id()));
    principals
}

/// The issuer of the subjects of Claude Code's agents.
const CLAUDE_CODE: Issuer = Issuer::new("claude-code");

/// The issuer of the subjects of Codex's threads.
const CODEX: Issuer = Issuer::new("codex");

/// The subject of a command that `agent` (a subagent's id, or [`MAIN`]) of the Claude Code session
/// whose key is `session` runs.
pub fn claude_code(session: &str, agent: &str) -> Result<String> {
    Ok(CLAUDE_CODE.agent(session, agent)?.to_string())
}

/// Whether `subject` is a Codex thread's.
pub fn is_codex_thread(subject: &str) -> bool {
    CODEX.issued(subject)
}

/// The subject of the Codex thread `thread`, of the session tree `session` (the id of the thread at
/// its root, which is `thread` itself for a thread that no other spawned). Codex's ids are UUIDs, so
/// every real one is valid.
pub fn codex(session: &str, thread: &str) -> Result<String> {
    Ok(CODEX.agent(session, thread)?.to_string())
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A stored subject is read by its first colon and the first slash after it, whatever stands in
    /// front: both forms fwd writes, one of a harness no code names, and one whose part is no id,
    /// which is read and cannot be made. A text with no slash, or with its first slash before its
    /// first colon, is no agent's.
    #[test]
    fn a_stored_subject_is_read_by_its_first_colon_and_slash_whatever_its_issuer() {
        for (subject, session, key, id) in [
            ("claude-code:s1/a7b8a42", "claude-code:s1", "s1", "a7b8a42"),
            ("codex:t-root/t-child", "codex:t-root", "t-root", "t-child"),
            ("zed9:s7/main", "zed9:s7", "s7", "main"),
            ("zed9:s7:x/a/b", "zed9:s7:x", "s7:x", "a/b"),
            ("zed9:s7/not an id", "zed9:s7", "s7", "not an id"),
        ] {
            let agent = Agent::read(subject).unwrap_or_else(|| panic!("{subject} is an agent's"));
            assert_eq!(agent.session().to_string(), session);
            assert_eq!((agent.session().key(), agent.id()), (key, id), "{subject}");
            assert_eq!(agent.to_string(), subject, "it is printed as it is stored");
        }
        for not_an_agents in ["github:1234", "zed9", "", "zed9/s7:main", "/zed9:s7/main"] {
            assert_eq!(Agent::read(not_an_agents), None, "{not_an_agents}");
        }
        assert_eq!(Issuer::new("zed9").agent("s7", MAIN).expect("three ids").to_string(), "zed9:s7/main");
        for (issuer, key, id, refused) in [
            ("zed 9", "s7", "a1", "`zed 9` is not an issuer"),
            ("zed9", "", "a1", "`` is not a session's key"),
            ("zed9", "s7", "a/b", "`a/b` is not an agent's id"),
        ] {
            let said = Issuer::new(issuer).agent(key, id).expect_err(refused).to_string();
            assert_eq!(said, format!("{refused}: an id is 1 to 128 letters, digits, `.`, `_` and `-`"));
        }
    }

    /// Two sessions are one where their issuer and their key are, so that a key two issuers give is
    /// two sessions' and a key that starts another is another session's. An agent whose id no
    /// constructor would take is found by its session as any other.
    #[test]
    fn a_session_includes_its_agents_and_none_of_another_issuers_or_another_key() {
        let session = Issuer::new("zed9").session("s1");
        for its_own in ["zed9:s1/main", "zed9:s1/a1", "zed9:s1/not an id"] {
            assert!(session.includes(its_own), "{its_own}");
        }
        for another in ["yak3:s1/main", "zed9:s10/main", "zed:s1/main", "github:s1", "zed9:s1"] {
            assert!(!session.includes(another), "{another}");
        }
    }

    #[test]
    fn the_own_thread_is_main_or_its_sessions_key_and_no_other_agent() {
        let own = |subject: &str| Agent::read(subject).expect("an agent's").is_own_thread();
        for issuer in ["claude-code", "codex", "zed9"] {
            assert!(own(&format!("{issuer}:s1/main")) && own(&format!("{issuer}:s1/s1")), "{issuer}");
            assert!(!own(&format!("{issuer}:s1/a1")) && !own(&format!("{issuer}:s1/s2")), "{issuer}");
        }
    }

    /// Two subjects are one agent's where they are the same text, or spell one session's own thread two
    /// ways; not those of two agents of a session, or of the own threads of two sessions.
    #[test]
    fn an_agent_is_the_same_by_either_spelling_of_its_sessions_own_thread() {
        let same = |a: &str, b: &str| {
            let agent = |subject: &str| Agent::read(subject).expect("an agent's");
            assert_eq!(agent(a).is_same(&agent(b)), agent(b).is_same(&agent(a)), "{a} and {b}");
            agent(a).is_same(&agent(b))
        };
        for (a, b) in [("zed9:s1/main", "zed9:s1/s1"), ("zed9:s1/main", "zed9:s1/main"), ("zed9:s1/a1", "zed9:s1/a1")] {
            assert!(same(a, b), "{a} and {b}");
        }
        for (a, b) in [("zed9:s1/main", "zed9:s1/a1"), ("zed9:s1/main", "zed9:s2/main"), ("zed9:s1/s1", "yak3:s1/s1")] {
            assert!(!same(a, b), "{a} and {b}");
        }
    }

    /// The agent a move binds a principal to under another key of its session is the same agent's, of
    /// the same issuer. An own thread spelled by its key has none, since it would be a subagent
    /// there, and nor has a subagent whose id is the other key, which would be the own thread there.
    #[test]
    fn the_same_agent_under_another_key_keeps_its_issuer_and_an_own_thread_spelled_by_its_key_has_none() {
        let under = |subject: &str, key: &str| {
            let agent = Agent::read(subject).expect("an agent's");
            agent.under(key).expect("a key").map(|agent| agent.to_string())
        };
        for issuer in ["claude-code", "codex", "zed9"] {
            let of = |rest: &str| format!("{issuer}:{rest}");
            assert_eq!(under(&of("c1/main"), "x"), Some(of("x/main")));
            assert_eq!(under(&of("c1/a7"), "x"), Some(of("x/a7")));
            assert_eq!(under(&of("c1/c1"), "x"), None, "an own thread spelled by its key");
            assert_eq!(under(&of("c1/x"), "x"), None, "the key is the agent's own id");
            assert_eq!(under(&of("c1/main"), MAIN), Some(of("main/main")), "`main` is the own thread under any key");
        }
        let refused =
            Agent::read("zed9:c1/main").expect("an agent's").under("not a key").expect_err("no subject holds it");
        assert!(refused.to_string().starts_with("`not a key` is not a session's key"), "{refused}");
    }

    /// An agent's id in another session of its issuer, an own thread spelled by its key included, and
    /// two sessions' own threads, which are two agents, both having the id `main`; not in its own
    /// session, nor another issuer's, nor another agent's id.
    #[test]
    fn an_agents_id_is_found_in_another_session_of_its_issuer_alone() {
        let elsewhere = |a: &str, b: &str| {
            let agent = |subject: &str| Agent::read(subject).expect("an agent's");
            agent(a).has_its_id_in_another_session(&agent(b))
        };
        assert!(elsewhere("zed9:s1/t", "zed9:s2/t") && elsewhere("zed9:t/t", "zed9:s2/t"));
        assert!(elsewhere("zed9:s1/main", "zed9:s2/main"));
        for (a, b) in [("zed9:s1/t", "zed9:s1/t"), ("zed9:s1/t", "yak3:s2/t"), ("zed9:s1/t", "zed9:s2/u")] {
            assert!(!elsewhere(a, b), "{a} and {b}");
        }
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
}
