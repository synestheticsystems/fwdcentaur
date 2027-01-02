//! The records a session's principals hold, with the person they are read for: all that decides in
//! which section of the view a record stands (`HeldRecords::listed`, in `sections`). The view is
//! drawn from it, and the counts held against the threshold are taken from it (`super::waiting`), so
//! that both are of one read and one selection.

use super::person::{Person, Reader};
use crate::former_ids::FormerIds;
use crate::messages::{self, Reply};
use crate::project_graph::ProjectGraph;
use crate::subject::Session;
use crate::working_set::{self, Extent, Holding, Known, Record, RecordKind, SectionKind, SessionHoldings};
use ankurah::EntityId;
use anyhow::Result;
use std::collections::{BTreeSet, HashMap};

/// What the principals bound to a session hold, and the person it is read for.
#[derive(Debug, Clone)]
pub struct HeldRecords {
    /// What each active principal of the session holds, those of its own thread first, then its
    /// subagents' ([`working_set::read_session`]).
    pub holdings: Vec<Holding>,
    /// What each retired principal of the session left on hold, in the same order
    /// ([`SessionHoldings::left_on_hold`]).
    pub(super) left_on_hold: Vec<Holding>,
    /// Every retired principal of the session ([`SessionHoldings::retired`]): the view listens to
    /// their tasks and to what is attached to them, and a session that has one has had agents,
    /// whatever it has now.
    pub(super) retired: BTreeSet<EntityId>,
    /// When an agent of the session, active or retired, last replied in the thread of each question that its
    /// agents asked or are asked, in milliseconds since the epoch; no entry for one none replied in.
    pub(super) last_replies: HashMap<EntityId, i64>,
    /// The person, with which of the questions that the session's agents asked or are asked they have answered,
    /// whoever each asks.
    pub person: Person,
}

/// What a working set is read for the view: the questions and the tasks assigned, those on hold with
/// their reasons, with neither the ready tasks nor the unread notifications, which are the agent's to
/// read and not the person's.
fn extent() -> Extent {
    Extent {
        sections: vec![SectionKind::AskedOfYou, SectionKind::YouAsked, SectionKind::Assigned],
        ready_in: None,
        ready: 0,
        unread: 0,
        hold_reasons: true,
    }
}

impl HeldRecords {
    /// Reads what the principals bound to the session `session` hold in the projects `known` holds,
    /// for the person `reader` names, which of the questions that person has answered, and when an
    /// agent of the session last replied to each. With no session the records are none, and the person
    /// is read all the same, since what keeps them from answering is said of any view.
    pub(super) async fn read(
        graph: &ProjectGraph,
        known: &Known,
        session: Option<&Session>,
        reader: Reader<'_>,
    ) -> Result<HeldRecords> {
        // Every project's, as `known` holds every project's principals.
        let former = match reader.former_id_start(known) {
            Some(start) => FormerIds::from_views(&graph.former_ids_starting(start).await?),
            None => FormerIds::default(),
        };
        let person = Person::resolve(known, reader, &former);
        let SessionHoldings { active: holdings, left_on_hold, retired } = match session {
            Some(session) => working_set::read_session(graph, known, session, &extent()).await?,
            None => SessionHoldings::default(),
        };
        let mut held = HeldRecords { holdings, left_on_hold, retired, last_replies: HashMap::new(), person };
        let (questions, agents) = (held.questions(), held.principals());
        for Reply { to, by, at, of_a_migration } in messages::replies_to_any(graph, &questions).await? {
            // An answer whose author cannot be read is not known to be the person's or an agent's.
            let Some(author) = by else { continue };
            if held.person.is(author) {
                held.person.answered.extend(to);
            } else if agents.contains(&author) {
                // One that a migration made names a writer it guessed, and so is nobody's reply; nor does
                // one whose time cannot be read say when the agent replied.
                let Some(at) = at.filter(|_| !of_a_migration) else { continue };
                for question in to {
                    let last = held.last_replies.entry(question).or_insert(at);
                    *last = at.max(*last);
                }
            }
        }
        Ok(held)
    }

    /// The questions the session's agents asked or are asked, answered or not.
    pub(super) fn questions(&self) -> BTreeSet<EntityId> {
        let asked_by = self.holdings.iter().flat_map(Holding::asked_by).map(|(r, _)| r.id);
        asked_by.chain(self.holdings.iter().flat_map(Holding::asked_of).map(|(r, _)| r.id)).collect()
    }

    /// Whether `principal` is an active principal of the session.
    pub(super) fn is_active(&self, principal: EntityId) -> bool {
        self.holdings.iter().any(|h| h.principal == principal)
    }

    /// Every principal of the session, active or retired.
    pub(super) fn principals(&self) -> BTreeSet<EntityId> {
        self.holdings.iter().map(|h| h.principal).chain(self.retired.iter().copied()).collect()
    }

    /// When the session last used `r`, one of these records, in milliseconds since the epoch: a question when
    /// it was asked, when its text was last edited or when an agent of the session last replied to it,
    /// whichever is latest; a task when it last changed. None where no such time could be read.
    pub(super) fn last_use(&self, r: &Record) -> Option<i64> {
        match r.kind {
            RecordKind::Ask(_) => r.created.max(r.changed).max(self.last_replies.get(&r.id).copied()),
            _ => r.changed,
        }
    }
}
