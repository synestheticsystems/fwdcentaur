//! What a person names a session by, a page's address or a command's argument, which session that
//! names among those the node's principals are bound to agents of, and which subjects a view of it
//! listens to. One function finds the session ([`SessionName::find`]): a name goes through the
//! records of conversations first (`crate::session_key::named`), so that the id of a conversation
//! names the session it belongs to, and no caller can look among the principals without them.

use super::{valid_id, Issuer, Session};
use crate::project_graph::ProjectGraph;
use crate::query::{selecting, starting, with_ids};
use crate::session_key::{self, Key};
use crate::working_set::Known;
use ankurah::ankql::ast::{Parsed, Predicate, Selection};
use anyhow::{bail, Result};
use std::collections::BTreeSet;
use std::fmt;

/// The name of a session: its key, or the id of any of its recorded conversations, which a harness
/// may show as the session's; or its full id, `<issuer>:<key>`, the part before the slash of its
/// agents' subjects, in which a conversation's id stands in for the key as well. Displayed, it is
/// the name as it is typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionName {
    issuer: Option<Issuer>,
    id: String,
}

impl fmt::Display for SessionName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.issuer {
            Some(issuer) => write!(f, "{}", issuer.session(&self.id)),
            None => f.write_str(&self.id),
        }
    }
}

impl SessionName {
    /// The name someone typed as `name`, refused where a part of it is no id.
    pub fn parse(name: &str) -> Result<SessionName> {
        let (issuer, id) = match name.split_once(':') {
            Some((issuer, id)) => (Some(issuer), id),
            None => (None, name),
        };
        if !issuer.is_none_or(valid_id) || !valid_id(id) {
            bail!(
                "`{name}` names no session: a session is named by its key, or by its issuer and its key, `<issuer>:<key>`, each 1 to 128 letters, digits, `.`, `_` and `-`"
            );
        }
        Ok(SessionName { issuer: issuer.map(Issuer::read), id: id.to_string() })
    }

    /// The session's key, or a conversation's id, without the issuer the name may have.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The session this names in the node of `graph`, any project's graph, among those the
    /// principals `known` holds are bound to agents of, retired ones included: the records of
    /// conversations lead its id to a key first, and which session that key names is then looked for
    /// among the principals' subjects.
    ///
    /// - A name with an issuer names that issuer's session under that key. It is taken as given only where
    ///   no principal is bound to an agent of that session and one is bound to an agent of the session
    ///   under the name's own id: the records say no issuer, so another issuer's session may have the
    ///   id of a conversation they lead elsewhere. An id alone is never taken as given.
    /// - A key alone names the session of the one issuer under which a principal is bound to an agent
    ///   of that key: no session where there is none, and no one session where there are several
    ///   ([`SessionFound::Several`]). An issuer that is no id counts for none, so that every full
    ///   id given can be asked for.
    pub async fn find(&self, graph: &ProjectGraph, known: &Known) -> Result<NamedSession> {
        let key = session_key::named(graph, &self.id).await?;
        Ok(self.among(key, known.subjects()))
    }

    /// The session this names among those `subjects` are of, `key` being the key the records lead its
    /// id to: the half of [`SessionName::find`] that reads no graph.
    fn among(&self, key: Key, subjects: impl IntoIterator<Item = String>) -> NamedSession {
        let resolved = SessionName { issuer: self.issuer.clone(), id: key.id.clone() };
        let Some(issuer) = &self.issuer else {
            let (mut issuers, mut holders) = (BTreeSet::new(), BTreeSet::new());
            for subject in subjects {
                let Some(issuer) = issuer_of(&subject) else { continue };
                let session = issuer.session(&key.id);
                if session.includes(&subject) {
                    holders.insert(session);
                }
                issuers.insert(issuer);
            }
            let mut holders: Vec<Session> = holders.into_iter().collect();
            holders.sort_by_cached_key(Session::to_string);
            let found = match holders.len() {
                0 | 1 => holders.pop().map_or(SessionFound::NoOne, SessionFound::One),
                _ => SessionFound::Several(holders),
            };
            let listened = vec![SessionSubjects::OfKeyAlone { key: key.id.clone(), issuers }];
            return NamedSession { key, name: resolved, found, listened };
        };
        let (kept, given) = (issuer.session(&key.id), issuer.session(&self.id));
        let (mut kept_is_held, mut given_is_held) = (false, false);
        for subject in subjects {
            kept_is_held |= kept.includes(&subject);
            given_is_held |= given.includes(&subject);
        }
        let mut listened = vec![SessionSubjects::Of(kept.clone())];
        if !kept_is_held && given != kept {
            // A principal bound under either next can change which session the name is.
            listened.push(SessionSubjects::Of(given.clone()));
        }
        let (name, session) = match (kept_is_held, given_is_held) {
            (false, true) => (self.clone(), given),
            _ => (resolved, kept),
        };
        NamedSession { key, name, found: SessionFound::One(session), listened }
    }
}

/// The issuer of `subject`, an agent's or not, where the text before its first colon is an id.
fn issuer_of(subject: &str) -> Option<Issuer> {
    subject.split_once(':').map(|(issuer, _)| issuer).filter(|issuer| valid_id(issuer)).map(Issuer::read)
}

/// What a session's name names ([`SessionName::find`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedSession {
    /// The key the records of conversations lead the name's id to, and where it comes from: the key of
    /// the session found, but for a name taken as given, whose session is under its own id.
    pub key: Key,
    /// The name by which an address or a command names the same again: with the session's key in
    /// place of a conversation's id, but for a name taken as given, and with an issuer where the name
    /// had one.
    pub name: SessionName,
    pub found: SessionFound,
    /// The subjects a reader of the session listens to in each project, whose changes can change what
    /// the name names or what the session holds: of a name with an issuer, those of its session alone,
    /// and while nobody is bound under the key, those of both sessions it can be.
    pub listened: Vec<SessionSubjects>,
}

/// The session a name names, among those the principals of the node are bound to agents of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionFound {
    /// A key alone under which no principal is bound to an agent, so that no issuer is known for it.
    NoOne,
    One(Session),
    /// A key alone that is the key of these sessions, each another issuer's, by their full ids: it
    /// names none of them, since each has an own thread and intentions of its own.
    Several(Vec<Session>),
}

impl SessionFound {
    /// The session found, where it is one.
    pub fn one(&self) -> Option<&Session> {
        match self {
            SessionFound::One(session) => Some(session),
            SessionFound::NoOne | SessionFound::Several(_) => None,
        }
    }
}

/// The subjects of the agents of a session, as a reader that follows the session listens to them in
/// a project, rather than to every principal, which every write changes as it stamps its author.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SessionSubjects {
    /// Those of a session named in full.
    Of(Session),
    /// Those of a session named by its key alone: under each of `issuers`, those the node's subjects
    /// had when the name was read, the subjects of that key; and any subject of another issuer, whose
    /// first may hold the key. The next read knows the issuer, and so listens to other subjects.
    OfKeyAlone { key: String, issuers: BTreeSet<Issuer> },
}

impl SessionSubjects {
    /// The selection of the principals bound to these subjects.
    pub fn selection(&self) -> Result<Selection<Parsed>> {
        let (key, issuers) = match self {
            SessionSubjects::Of(session) => return Ok(selecting(agents_of(session))),
            SessionSubjects::OfKeyAlone { key, issuers } => (key, issuers),
        };
        // The browser's IndexedDB engine fails a whole read, a live query as a fetch, on a row that
        // lacks a property the predicate compares, where SQLite skips the row (Ankurah task g5M3ZVqe,
        // seen in Ankurah 0.10.2), and a person's principal has no subject, so the comparisons are
        // guarded by IS NOT NULL, which selects the same rows. The one range of a session named in
        // full is read from an index, which meets no such row.
        let bound = with_ids("subject IS NOT NULL", &[])?.predicate;
        let any =
            |ranges: Vec<Predicate<Parsed>>| ranges.into_iter().reduce(|a, b| Predicate::Or(Box::new(a), Box::new(b)));
        let of_the_key = any(issuers.iter().map(|issuer| agents_of(&issuer.session(key))).collect());
        let of_a_known_issuer =
            any(issuers.iter().map(|issuer| starting("subject", &format!("{}:", issuer.0))).collect());
        // Neither range is there while the node holds no subject, and any that comes is listened to.
        let (Some(of_the_key), Some(of_a_known_issuer)) = (of_the_key, of_a_known_issuer) else {
            return Ok(selecting(bound));
        };
        let of_no_known_issuer = Predicate::Not(Box::new(of_a_known_issuer));
        let either = Predicate::Or(Box::new(of_the_key), Box::new(of_no_known_issuer));
        Ok(selecting(Predicate::And(Box::new(bound), Box::new(either))))
    }
}

/// The subjects of `session`'s agents, as one range of the text the store compares by its bytes.
fn agents_of(session: &Session) -> Predicate<Parsed> {
    starting("subject", &format!("{session}/"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::evaluate;
    use crate::session_key::Origin;
    use ankurah::Value;

    /// What `name` names among `subjects`, where the records lead its id to `key`.
    fn named(name: &str, key: &str, subjects: &[&str]) -> NamedSession {
        let name = SessionName::parse(name).expect("a session's name");
        let key = Key { id: key.to_string(), origin: Origin::App };
        name.among(key, subjects.iter().map(|s| s.to_string()))
    }

    /// Whether a principal bound to `subject`, or to none, is one of those `subjects` selects.
    fn selects(subjects: &SessionSubjects, subject: Option<&str>) -> bool {
        let row: Vec<_> = subject.into_iter().map(|s| ("subject", Value::String(s.into()))).collect();
        let selection = subjects.selection().expect("a selection");
        evaluate(&selection, &row).unwrap_or_else(|error| panic!("{subject:?}: {error}"))
    }

    #[test]
    fn a_session_is_named_by_its_key_or_by_its_issuer_and_key_and_by_nothing_else() {
        for name in ["s1", "zed9:s1", "claude-code:local_0a"] {
            assert_eq!(SessionName::parse(name).expect("a name").to_string(), name);
        }
        assert_eq!(SessionName::parse("zed9:s1").expect("a name").id(), "s1");
        for name in ["", "one session", "zed9:", ":s1", "zed9:s1:x", "zed9:s1/main"] {
            let refused = SessionName::parse(name).expect_err(name).to_string();
            assert_eq!(
                refused,
                format!("`{name}` names no session: a session is named by its key, or by its issuer and its key, `<issuer>:<key>`, each 1 to 128 letters, digits, `.`, `_` and `-`")
            );
        }
    }

    /// A key alone names the session of the one issuer that holds it, no session where none does, and
    /// none of several, whose full ids are given in order. An issuer that is no id holds none, and
    /// nor does a person's account.
    #[test]
    fn a_key_alone_names_the_session_of_the_one_issuer_that_holds_it() {
        let of = |issuer: &'static str| Issuer::new(issuer).session("s1");
        let others = ["yak3:s10/main", "zed 9:s1/main", "github:s1"];
        let found = |held: &[&str]| named("s1", "s1", &[&others[..], held].concat()).found;
        assert_eq!(found(&[]), SessionFound::NoOne);
        assert_eq!(found(&["zed9:s1/main", "zed9:s1/a1"]), SessionFound::One(of("zed9")));
        assert_eq!(found(&["ab:s1/a1", "ab-c:s1/main"]), SessionFound::Several(vec![of("ab-c"), of("ab")]));
    }

    /// A name with an issuer names that issuer's session under the key the records lead to, whatever
    /// a move left bound under the conversation's own id, and while nobody is bound under either; and
    /// the session as given only where nobody is bound under the key and somebody is under the id as
    /// given. While nobody is bound under the key, both are listened to.
    #[test]
    fn a_full_name_is_taken_as_given_only_where_somebody_is_bound_under_it_and_nobody_under_the_key() {
        let of = |key: &str| Issuer::new("zed9").session(key);
        let led = named("zed9:c1", "x", &["zed9:c1/main", "zed9:x/main"]);
        assert_eq!((led.name.to_string(), led.found), ("zed9:x".to_string(), SessionFound::One(of("x"))));
        assert_eq!(led.listened, [SessionSubjects::Of(of("x"))]);
        let given = named("zed9:c1", "x", &["zed9:c1/main", "yak3:x/main"]);
        assert_eq!((given.name.to_string(), given.found), ("zed9:c1".to_string(), SessionFound::One(of("c1"))));
        assert_eq!(given.listened, [SessionSubjects::Of(of("x")), SessionSubjects::Of(of("c1"))]);
        let nobody = named("zed9:c1", "x", &["yak3:c1/main", "yak3:x/main"]);
        assert_eq!((nobody.name.to_string(), nobody.found), ("zed9:x".to_string(), SessionFound::One(of("x"))));
        assert_eq!(nobody.listened, given.listened);
    }

    /// A session named in full is one range of the subjects: its agents', and not those of a session
    /// whose key starts the same, of another issuer under the same key, or a person's, who has none.
    #[test]
    fn a_session_named_in_full_is_listened_to_as_one_range() {
        let subjects = SessionSubjects::Of(Issuer::new("zed9").session("s1"));
        assert_eq!(
            subjects.selection().expect("a selection").to_string(),
            r#""subject" >= 'zed9:s1/' AND "subject" < 'zed9:s10'"#
        );
        for listened in ["zed9:s1/main", "zed9:s1/a1", "zed9:s1/s1"] {
            assert!(selects(&subjects, Some(listened)), "{listened}");
        }
        for another in ["zed9:s10/main", "zed9:s1", "yak3:s1/main", "zed9:s/main"] {
            assert!(!selects(&subjects, Some(another)), "{another}");
        }
        let no_subject = evaluate(&subjects.selection().expect("a selection"), &[]);
        assert_ne!(no_subject, Ok(true), "a principal with no subject");
    }

    /// A session named by its key alone is listened to under each issuer the node's subjects have,
    /// and so is any subject of another issuer, which may be the first to hold the key: one that
    /// sorts before, between or after the known ones, and one that is no id. No other session of a
    /// known issuer is, nor a principal with no subject, which every engine must answer rather than
    /// fail on. While no issuer is known, any subject is.
    #[test]
    fn a_key_alone_is_listened_to_under_each_known_issuer_and_for_any_subject_of_an_unknown_one() {
        // `ab-c:` sorts before `ab:`, though `ab` sorts before `ab-c`.
        let known = named("s1", "s1", &["ab:s9/main", "ab-c:s1/main", "github:1234"]);
        let [subjects] = &known.listened[..] else { panic!("one: {known:?}") };
        for listened in [
            "ab:s1/main",
            "ab-c:s1/a1",
            "github:s1/main",
            "aa:s9/main",
            "ab-b:s9/main",
            "ab-d:s9/main",
            "abc:s9/main",
            "zed9:s9/main",
            "zed 9:s9/main",
            "no colon",
        ] {
            assert!(selects(subjects, Some(listened)), "{listened}");
        }
        for another in ["ab:s9/main", "ab:s10/main", "ab-c:s9/s1", "github:1234"] {
            assert!(!selects(subjects, Some(another)), "{another}");
        }
        assert!(!selects(subjects, None));
        let none_known = named("s1", "s1", &[]);
        let [subjects] = &none_known.listened[..] else { panic!("one: {none_known:?}") };
        assert!(selects(subjects, Some("zed9:s9/main")) && !selects(subjects, None));
    }
}
