//! Who answers for a question once it is asked: the agent that weighs whether it still wants its
//! answer, and lowers or withdraws it. That is whoever asked it, until its asker retires or another
//! agent succeeds it. From then on it is an agent at work that carries on the asker's job, or the job
//! of the asker's session, where there is one ([`Answerer`]). Where a record that would say who it is
//! does not read, that is said ([`AnswererNotKnown`]) and never taken for a question that no one
//! answers for, which readers leave out of what waits on someone.

use crate::model::PrincipalView;
use crate::routing::Successors;
use crate::rules::short_id;
use crate::subject::{Agent, Session};
use ankurah::EntityId;
use std::collections::HashMap;

/// Who answers for a question: the one principal at work that does, by how it came to. A principal is
/// at work while it is not retired (`Principal::active`), whether or not an agent is bound to it.
///
/// The first of these that is at work answers:
///
/// 1. the asker;
/// 2. the last of the principals that succeeded the asker in turn;
/// 3. the own thread of the session the asker worked in, or the last of the principals that succeeded
///    that own thread in turn, in whichever project.
///
/// An own thread may have principals in several projects, and may have several in one. They are taken
/// one at a time, each with its own successors: that principal, else the last that succeeded it, and
/// only then the next one. So where the own thread was succeeded in the asker's project, its successor
/// there answers, whom a reply to the question reaches, though the own thread is at work in another
/// project still. The order is the same whatever order they were read in, so that every reader names
/// the same principal for one question: those of the asker's project first, then those of the other
/// projects by the project's id, and those of one project by their own id.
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
    /// No principal at work answers for it: every step was read, and none of them led to one.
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

/// Who answers for a question is not known, which is not to say that no one does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AnswererNotKnown {
    /// Its asker is none of the principals the [`Answering`] was made from, as for a reader of one
    /// project's principals where a question moved there with its task from another.
    #[error("who answers for this question is not known: its asker {} is none of the principals read", short_id(.asker))]
    AskerNotAmong { asker: EntityId },
    /// A principal that succeeded its asker, or its session's own thread, is none of them.
    #[error("who answers for this question is not known: {}, which took over a job it hangs on, is none of the principals read", short_id(.successor))]
    SuccessorNotAmong { successor: EntityId },
    /// A step hangs on a field of `principal`'s record that does not read.
    #[error("who answers for this question could not be read: the record of the principal {} does not say {field}", short_id(.principal))]
    FieldNotRead { principal: EntityId, field: PrincipalField },
}

/// A field of a principal's record that who answers for a question hangs on, worded as what the
/// record says by it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PrincipalField {
    #[error("whether it is retired (`active`)")]
    Active,
    #[error("who succeeded it (`succeeded_by`)")]
    SucceededBy,
    #[error("which agent of which session it is (`subject`)")]
    Subject,
    #[error("which project it is of (`project`)")]
    Project,
}

/// The principals that say who answers for what any of them asked, taken in once for every question.
pub struct Answering {
    principals: HashMap<EntityId, Among>,
    successors: Successors,
    /// The sessions' own threads, by project and then by id.
    own_threads: Vec<EntityId>,
    /// The principal with the least id among those whose subject does not read, any of which may be
    /// an own thread that is not among `own_threads`.
    subject_not_read: Option<EntityId>,
}

/// What of a principal says whether it answers for a question, each field that does not read as an
/// error that names it: only the questions whose steps hang on that field meet it.
struct Among {
    at_work: Result<bool, AnswererNotKnown>,
    /// Whether it says who succeeded it, or that no one did: a successor is read from `successors`.
    succession: Result<(), AnswererNotKnown>,
    /// The agent its subject names; none where it has no subject, or one that names no agent.
    agent: Result<Option<Agent>, AnswererNotKnown>,
    project: Result<EntityId, AnswererNotKnown>,
}

impl Among {
    fn of(view: &PrincipalView) -> Among {
        let not_read = |field| AnswererNotKnown::FieldNotRead { principal: view.id(), field };
        let succession = match view.succeeded_by() {
            Ok(Some(successor)) => successor.id().is_ok(),
            Ok(None) => true,
            Err(_) => false,
        };
        Among {
            at_work: view.active().map_err(|_| not_read(PrincipalField::Active)),
            succession: succession.then_some(()).ok_or(not_read(PrincipalField::SucceededBy)),
            agent: view
                .subject()
                .map(|subject| subject.as_deref().and_then(Agent::read))
                .map_err(|_| not_read(PrincipalField::Subject)),
            project: view.project().ok().and_then(|project| project.id().ok()).ok_or(not_read(PrincipalField::Project)),
        }
    }
}

impl Answering {
    /// Who answers for what any of `principals` asked. They are every project's (`working_set::Known`):
    /// a question may have moved from the project it was asked in, and an own thread may be at work in
    /// another project than its subagent's alone. A principal whose record does not read in part is
    /// kept with what does not, and is met by the questions that hang on it alone.
    pub fn among<'a>(principals: impl IntoIterator<Item = &'a PrincipalView>) -> Answering {
        let views: Vec<&PrincipalView> = principals.into_iter().collect();
        let successors = Successors::of(views.iter().copied());
        let principals: HashMap<EntityId, Among> = views.into_iter().map(|p| (p.id(), Among::of(p))).collect();
        let mut own_threads: Vec<EntityId> = principals
            .iter()
            .filter(|(_, p)| matches!(&p.agent, Ok(Some(agent)) if agent.is_own_thread()))
            .map(|(id, _)| *id)
            .collect();
        own_threads.sort_by_key(|id| (principals[id].project.ok(), *id));
        let subject_not_read = principals.iter().filter(|(_, p)| p.agent.is_err()).map(|(id, _)| *id).min();
        Answering { principals, successors, own_threads, subject_not_read }
    }

    /// Who answers for a question that `asker` asked, by the steps and the order [`Answerer`] gives.
    /// Each step is read before the next is taken, so a field that does not read ends them where the
    /// answer hangs on it.
    pub fn answers_for(&self, asker: EntityId) -> Result<Answerer, AnswererNotKnown> {
        let asked_by = self.principals.get(&asker).ok_or(AnswererNotKnown::AskerNotAmong { asker })?;
        if asked_by.at_work? {
            return Ok(Answerer::Asker(asker));
        }
        if let Some(successor) = self.last_successor_at_work(asker, asked_by)? {
            return Ok(Answerer::Successor(successor));
        }
        let Some(agent) = asked_by.agent.as_ref().map_err(|not_read| *not_read)? else {
            return Ok(Answerer::NoOne);
        };
        for (id, own_thread) in self.own_threads_of_its_session(asked_by, agent.session())? {
            if own_thread.at_work? {
                return Ok(Answerer::OwnThread(id));
            }
            if let Some(successor) = self.last_successor_at_work(id, own_thread)? {
                return Ok(Answerer::OwnThreadsSuccessor(successor));
            }
        }
        // One whose subject does not read may be the own thread that was not found at work above.
        match self.subject_not_read {
            Some(principal) => Err(AnswererNotKnown::FieldNotRead { principal, field: PrincipalField::Subject }),
            None => Ok(Answerer::NoOne),
        }
    }

    /// The principal at the end of `principal`'s succession, which what would reach `principal`
    /// reaches (`routing`), while it is at work; none where no one succeeded it, or the last that did
    /// has retired.
    fn last_successor_at_work(
        &self,
        principal: EntityId,
        record: &Among,
    ) -> Result<Option<EntityId>, AnswererNotKnown> {
        record.succession?;
        let Some(successor) = self.successors.chain(principal).last().copied() else { return Ok(None) };
        let last = self.principals.get(&successor).ok_or(AnswererNotKnown::SuccessorNotAmong { successor })?;
        last.succession?;
        Ok(last.at_work?.then_some(successor))
    }

    /// The principals of the own thread of `session`, the one `asked_by` worked in, in the order they
    /// are taken in.
    fn own_threads_of_its_session(
        &self,
        asked_by: &Among,
        session: &Session,
    ) -> Result<Vec<(EntityId, &Among)>, AnswererNotKnown> {
        let of_its_session = self
            .own_threads
            .iter()
            .map(|id| (*id, &self.principals[id]))
            .filter(|(_, p)| matches!(&p.agent, Ok(Some(own)) if own.session() == session));
        let (mut here, mut elsewhere) = (Vec::new(), Vec::new());
        for (id, own_thread) in of_its_session {
            let there = if own_thread.project? == asked_by.project? { &mut here } else { &mut elsewhere };
            there.push((id, own_thread));
        }
        here.append(&mut elsewhere);
        Ok(here)
    }
}
