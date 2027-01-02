//! Whoever searches, and what is active in their session.
//!
//! The same words asked from different work want different records first, and whoever asks has to see why
//! one is there. So where a searcher works has a part in every search: in what is brought forward, in the
//! order, in the numbers behind it and in the reason a line gives. Nothing here orders a record without a
//! searcher.
//!
//! The crate knows no harness and does not know which principal is the person, so it says neither what
//! is active in a session nor what waits on the person: its caller reads both from the store.

use crate::{SearchIndex, SearchIndexError, SearchReach, SearchedKind};
use std::collections::HashSet;

/// Whoever searches.
#[derive(Debug, Clone, Copy)]
pub struct Searcher<'a> {
    /// The project the search is asked from, by its id.
    pub project: &'a str,
    /// The scopes the searcher stands in, by their ids: the one its command found, or else those the
    /// active tasks of its session are worked in.
    pub scopes: &'a [&'a str],
    /// Its session, and none when no session is known for it. It stands on its project and its scopes
    /// all the same.
    pub session: Option<Session<'a>>,
}

/// The session a searcher belongs to: an agent's own thread and all its subagents, any of which
/// searches as the whole session does. One outside every session stands on itself as on a session of its own.
#[derive(Debug, Clone, Copy)]
pub struct Session<'a> {
    /// The name of the searcher itself, by which an answer says whom it took the searcher to be, and none where
    /// it is not known which of the session's agents searches. What is active leans and lifts either way.
    pub searcher: Option<&'a str>,
    /// Whether the searcher is outside every session, as a person is. What is active is then said to be so for it, and not in a session.
    pub alone: bool,
    pub active: &'a [ActiveThing<'a>],
}

/// A record that is active in a session: a task that is worked on now, an active intention, an open
/// question, whatever is attached to it, and what it waits on the person for.
#[derive(Debug, Clone, Copy)]
pub struct ActiveThing<'a> {
    pub record: &'a str,
    pub kind: SearchedKind,
    pub comes_by: ComesBy<'a>,
}

/// How a session comes to an active thing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComesBy<'a> {
    /// The searcher itself holds it.
    Searcher,
    /// Another agent of the session holds it, by its name.
    Agent(&'a str),
    /// The session waits on the person for it: a task of the person's that one of its tasks depends on,
    /// a proposed decision that one of them cites. The session does not hold it.
    WaitsOnThePerson,
}

/// Who of a session holds a record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeldBy {
    /// The searcher itself.
    Searcher,
    /// Another agent of its session, by name.
    Agent(String),
    /// The session as a whole: it is one of its scopes.
    Session,
}

/// Where a search asked from `project` looks: in that project, or in every one.
pub(super) fn reach_from(project: &str, every_project: bool) -> SearchReach<'_> {
    match every_project {
        true => SearchReach::of(project).widened(),
        false => SearchReach::of(project),
    }
}

impl<'a> Searcher<'a> {
    /// Where its search looks: in its own project, or in every one.
    pub(crate) fn reach(&self, every_project: bool) -> SearchReach<'a> {
        reach_from(self.project, every_project)
    }

    pub(crate) fn active(&self) -> &'a [ActiveThing<'a>] {
        self.session.map_or(&[], |session| session.active)
    }

    /// Who of the session holds `record`, the searcher before another agent, and none for a record that
    /// the session does not hold.
    pub(crate) fn held_by(&self, record: &str) -> Option<HeldBy> {
        if self.scopes.contains(&record) {
            return Some(HeldBy::Session);
        }
        let ways = || self.active().iter().filter(|thing| thing.record == record).map(|thing| thing.comes_by);
        if ways().any(|way| way == ComesBy::Searcher) {
            return Some(HeldBy::Searcher);
        }
        ways().find_map(|way| match way {
            ComesBy::Agent(name) => Some(HeldBy::Agent(name.to_owned())),
            ComesBy::Searcher | ComesBy::WaitsOnThePerson => None,
        })
    }

    /// Whether the session waits on the person for `record`, and does not hold it as well.
    pub(crate) fn waits_on_the_person_for(&self, record: &str) -> bool {
        let is_waited_for =
            |thing: &ActiveThing<'_>| thing.record == record && thing.comes_by == ComesBy::WaitsOnThePerson;
        self.active().iter().any(is_waited_for) && self.held_by(record).is_none()
    }

    /// The records the session holds: its scopes, and its active things but those it waits on the person
    /// for.
    pub(crate) fn held(&self) -> impl Iterator<Item = &'a str> {
        self.scopes.iter().copied().chain(self.active_and_held().map(|thing| thing.record))
    }

    fn active_and_held(&self) -> impl Iterator<Item = &'a ActiveThing<'a>> {
        self.active().iter().filter(|thing| thing.comes_by != ComesBy::WaitsOnThePerson)
    }

    /// What its query leans toward: its scopes, and every active thing, however the session comes to it. Each
    /// stands once, by the first of those ways. The nearest to the searcher stand first, so that whoever takes
    /// only so many of them loses the least: its scopes, what it holds itself, what other agents of the session
    /// hold, and what the session waits on the person for.
    pub(crate) fn leans_toward(&self) -> Vec<&'a str> {
        let mut active: Vec<&ActiveThing<'_>> = self.active().iter().collect();
        // The sort keeps those of one way in the order they were given in.
        active.sort_by_key(|thing| match thing.comes_by {
            ComesBy::Searcher => 0,
            ComesBy::Agent(_) => 1,
            ComesBy::WaitsOnThePerson => 2,
        });
        let mut records: Vec<&str> = Vec::new();
        for record in self.scopes.iter().copied().chain(active.into_iter().map(|thing| thing.record)) {
            if !records.contains(&record) {
                records.push(record);
            }
        }
        records
    }
}

impl SearchIndex {
    /// What the session of `searcher` holds, and the messages on it. An answer would fill with these, were
    /// they brought forward or lifted for the session: the agent has them. A scope is a place and no thread
    /// of the session's, so a message on one is not among them: it is a record of that scope like any other.
    ///
    /// It takes a read for each held thing but a scope, so a search reads it once, for both.
    pub(crate) fn held_and_on_it(&self, searcher: &Searcher<'_>) -> Result<HashSet<String>, SearchIndexError> {
        let mut records: HashSet<String> = searcher.held().map(str::to_owned).collect();
        for held in searcher.active_and_held().filter(|thing| thing.kind != SearchedKind::Scope) {
            records.extend(self.messages_on(held.record)?);
        }
        Ok(records)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::made_up::{holds, lead};

    #[test]
    fn a_record_that_a_session_comes_to_in_several_ways_is_held_by_the_searcher_before_another_agent() {
        let comes_by = |comes_by| ActiveThing { comes_by, ..holds("task-a") };
        let (anothers, waited_for) = (comes_by(ComesBy::Agent("quay-builder")), comes_by(ComesBy::WaitsOnThePerson));
        let held_by = |active: &[ActiveThing<'_>]| lead(&["scope-quay"], active).held_by("task-a");
        assert_eq!(held_by(&[waited_for, anothers, holds("task-a")]), Some(HeldBy::Searcher));
        assert_eq!(held_by(&[waited_for, anothers]), Some(HeldBy::Agent("quay-builder".into())));
        assert_eq!(held_by(&[waited_for]), None, "what it waits on the person for it does not hold");
        let waits = |active: &[ActiveThing<'_>]| lead(&[], active).waits_on_the_person_for("task-a");
        assert_eq!([waits(&[waited_for]), waits(&[waited_for, anothers]), waits(&[])], [true, false, false]);
        assert_eq!(lead(&["scope-quay"], &[]).held_by("scope-quay"), Some(HeldBy::Session));
    }

    #[test]
    fn a_query_leans_toward_each_thing_once_and_what_is_nearest_to_the_searcher_stands_first() {
        let comes_by = |record, comes_by| ActiveThing { comes_by, ..holds(record) };
        let agent = ComesBy::Agent("quay-builder");
        let active = [
            comes_by("waited-for", ComesBy::WaitsOnThePerson),
            comes_by("both", ComesBy::WaitsOnThePerson),
            comes_by("hers", agent),
            comes_by("both", agent),
            holds("mine-b"),
            holds("scope-attached"),
            holds("mine-a"),
            holds("both"),
        ];
        let searcher = lead(&["scope-quay", "scope-attached"], &active);
        let expected = ["scope-quay", "scope-attached", "mine-b", "mine-a", "both", "hers", "waited-for"];
        assert_eq!(searcher.leans_toward(), expected);
    }
}
