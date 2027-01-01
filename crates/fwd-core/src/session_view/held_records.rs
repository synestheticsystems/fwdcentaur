//! The records a session's principals hold, with the person they are read for: all that decides in
//! which section of the view a record stands (`HeldRecords::listed`, in `sections`). The view is
//! drawn from it, and the counts held against the threshold are taken from it (`super::waiting`), so
//! that both are of one read and one selection.

use super::person::{Person, Reader};
use crate::former_ids::FormerIds;
use crate::project_graph::ProjectGraph;
use crate::subject::Session;
use crate::working_set::{self, Extent, Holding, Known, SectionKind, SessionHoldings};
use ankurah::EntityId;
use ankurah_commons::messaging::MessageView;
use anyhow::Result;
use std::collections::BTreeSet;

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
    /// The person, with which of the questions that ask them they have answered.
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
    /// for the person `reader` names, and which of the questions that ask that person they have
    /// answered. With no session the records are none, and the person is read all the same, since
    /// what keeps them from answering is said of any view.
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
        let mut held = HeldRecords { holdings, left_on_hold, retired, person };
        let questions = held.asked_of_the_person();
        for (_, (said, written, _)) in graph.answers_to_any(&questions).await? {
            // An answer whose author cannot be read is not known to be the person's.
            if written.by().ok().and_then(|by| by.id().ok()).is_some_and(|author| held.person.is(author)) {
                held.person.answered.extend(answered_by(&said).filter(|id| questions.contains(id)));
            }
        }
        Ok(held)
    }

    /// The questions the session's agents asked the person, answered or not.
    pub(super) fn asked_of_the_person(&self) -> BTreeSet<EntityId> {
        let asked = self.holdings.iter().flat_map(Holding::asked_by);
        asked.filter(|(r, to)| self.person.asked(r, to)).map(|(r, _)| r.id).collect()
    }
}

/// The messages `said` answers: the one it replies to, and the one that opens its thread.
fn answered_by(said: &MessageView) -> impl Iterator<Item = EntityId> {
    [said.reply_to(), said.thread()].into_iter().filter_map(|to| to.ok()??.id().ok())
}
