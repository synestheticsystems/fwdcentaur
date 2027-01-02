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
//! agent need not register (docs/DECISIONS.md, D306 and D307). Each recognizer owns the issuer of
//! its subjects: fwd-core knows none by its word, and an [`Issuer`] gives its word to be printed and
//! not to be compared.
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
pub use acting::{caller, caller_bound, principal_among, principal_of, unnamed, SeveralNotRetired};
pub use session_name::{NamedSession, SessionFound, SessionName, SessionSubjects};

use crate::model::PrincipalView;
use ankurah::property::PropertyAccessError;
use anyhow::{bail, Result};
use std::borrow::Cow;
use std::fmt;

/// The id of a session's own thread, as a recognizer gives it where the harness gives the thread
/// none.
pub const MAIN: &str = "main";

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

/// The word in front of a subject, which the recognizer of a harness gives. What is offered here
/// compares two issuers, or makes from one the sessions and the agents it is in front of. Displayed,
/// it is its word, for the names and the sentences that say it: no module other than its recognizer
/// decides anything by the word.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Issuer(Cow<'static, str>);

impl fmt::Display for Issuer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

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
        write!(f, "{}:{}", self.issuer, self.key)
    }
}

impl Session {
    /// The session the stored text `id` names, by its first colon; none where it has no colon.
    pub fn read(id: &str) -> Option<Session> {
        let (issuer, key) = id.split_once(':')?;
        Some(Issuer::read(issuer).session(key))
    }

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
            assert_eq!(Session::read(session).as_ref(), Some(agent.session()), "a session is read as it is stored");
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
}
