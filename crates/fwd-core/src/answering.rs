//! Who answers for a question once it is asked: the agent that weighs whether it still wants its
//! answer, and lowers or withdraws it. That is whoever asked it, until its asker retires or another
//! agent succeeds it. From then on it is an agent at work that carries on the asker's job, or the job
//! of the asker's session, where there is one ([`Answerer`]).

use crate::model::PrincipalView;
use crate::routing::Successors;
use crate::rules::short_id;
use crate::subject;
use ankurah::EntityId;
use std::collections::HashMap;

/// Who answers for a question: the one principal at work that does, by how it came to. A principal is
/// at work while it is not retired (`Principal::active`), whether or not an agent is bound to it.
///
/// The first of these that is at work answers:
///
/// 1. the asker;
/// 2. the last of the principals that succeeded the asker in turn;
/// 3. the own thread of the session the asker worked in, in whichever project;
/// 4. the last of the principals that succeeded that own thread in turn.
///
/// An own thread may have principals in several projects, and may have several in one. They are taken
/// in one order, for the third step and for the fourth, whatever order they were read in: those of the
/// asker's project first, then those of the other projects by the project's id, and those of one
/// project by their own id. So every reader names the same principal for one question.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answerer {
    /// Whoever asked it.
    Asker(EntityId),
    /// The last of the principals that succeeded its asker.
    Successor(EntityId),
    /// The own thread of the session its asker worked in.
    OwnThread(EntityId),
    /// The last of the principals that succeeded the own thread of the session its asker worked in,
    /// which may be of another session.
    OwnThreadsSuccessor(EntityId),
    /// No principal at work answers for it.
    NoOne,
}

impl Answerer {
    /// The principal that answers for the question; none where no one does.
    pub fn principal(self) -> Option<EntityId> {
        match self {
            Answerer::Asker(id)
            | Answerer::Successor(id)
            | Answerer::OwnThread(id)
            | Answerer::OwnThreadsSuccessor(id) => Some(id),
            Answerer::NoOne => None,
        }
    }
}

/// A question's asker is none of the principals an [`Answering`] was made from, so who answers for
/// the question is not known, which is not to say that no one does: a question that moved with its
/// task was asked by a principal of another project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("{} asked this question and is none of the principals read, so who answers for it is not known", short_id(.asker))]
pub struct AskerNotAmong {
    pub asker: EntityId,
}

/// The principals that say who answers for what any of them asked, taken in once for every question.
pub struct Answering {
    principals: HashMap<EntityId, Among>,
    successors: Successors,
    /// The sessions' own threads, by project and then by id.
    own_threads: Vec<EntityId>,
}

/// What of a principal says whether it answers for a question. A field that does not read counts as
/// one that is not set, so that one principal's record keeps no other's question from its answerer.
struct Among {
    at_work: bool,
    subject: Option<String>,
    project: Option<EntityId>,
}

impl Answering {
    /// Who answers for what any of `principals` asked. They are every project's (`working_set::Known`):
    /// a question may have moved from the project it was asked in, and an own thread may be at work in
    /// another project than its subagent's alone.
    pub fn among<'a>(principals: impl IntoIterator<Item = &'a PrincipalView>) -> Answering {
        let views: Vec<&PrincipalView> = principals.into_iter().collect();
        let successors = Successors::of(views.iter().copied());
        let principals: HashMap<EntityId, Among> = views
            .into_iter()
            .map(|p| {
                let among = Among {
                    at_work: p.active().unwrap_or(false),
                    subject: p.subject().ok().flatten(),
                    project: p.project().ok().and_then(|project| project.id().ok()),
                };
                (p.id(), among)
            })
            .collect();
        let mut own_threads: Vec<EntityId> = principals
            .iter()
            .filter(|(_, p)| p.subject.as_deref().is_some_and(subject::is_main_thread))
            .map(|(id, _)| *id)
            .collect();
        own_threads.sort_by_key(|id| (principals[id].project, *id));
        Answering { principals, successors, own_threads }
    }

    /// Who answers for a question that `asker` asked, by the steps and the order [`Answerer`] gives.
    pub fn answers_for(&self, asker: EntityId) -> Result<Answerer, AskerNotAmong> {
        let asked_by = self.principals.get(&asker).ok_or(AskerNotAmong { asker })?;
        if asked_by.at_work {
            return Ok(Answerer::Asker(asker));
        }
        if let Some(successor) = self.last_successor_at_work(asker) {
            return Ok(Answerer::Successor(successor));
        }
        let own_threads = self.own_threads_of_its_session(asked_by);
        if let Some(own_thread) = own_threads.iter().copied().find(|id| self.is_at_work(*id)) {
            return Ok(Answerer::OwnThread(own_thread));
        }
        let successor = own_threads.into_iter().find_map(|id| self.last_successor_at_work(id));
        Ok(successor.map_or(Answerer::NoOne, Answerer::OwnThreadsSuccessor))
    }

    fn is_at_work(&self, principal: EntityId) -> bool {
        self.principals.get(&principal).is_some_and(|p| p.at_work)
    }

    /// The principal at the end of `principal`'s succession, which what would reach `principal`
    /// reaches (`routing`), while it is at work.
    fn last_successor_at_work(&self, principal: EntityId) -> Option<EntityId> {
        self.successors.chain(principal).last().copied().filter(|last| self.is_at_work(*last))
    }

    /// The principals of the own thread of the session `asked_by` worked in, those of its project
    /// first; none for one bound to no agent of a session.
    fn own_threads_of_its_session(&self, asked_by: &Among) -> Vec<EntityId> {
        let Some(subject) = &asked_by.subject else { return Vec::new() };
        let of_its_session = |id: &EntityId| {
            self.principals[id].subject.as_deref().is_some_and(|own| subject::same_session(own, subject))
        };
        let (here, elsewhere): (Vec<EntityId>, Vec<EntityId>) = self
            .own_threads
            .iter()
            .copied()
            .filter(of_its_session)
            .partition(|id| self.principals[id].project == asked_by.project);
        [here, elsewhere].concat()
    }
}
