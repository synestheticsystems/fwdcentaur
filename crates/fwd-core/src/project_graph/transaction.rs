//! The writes of a project's graph: each is made in a transaction that makes and changes that
//! project's records alone, but for the two that [`ProjectTransaction`] names.

use super::ownership::{create_owned_by, Owner};
use super::write_gate::{self, WriteGate};
use super::{InProjectView, NewRecord, ProjectGraph, ProjectGraphError};
use crate::model::*;
use ankurah::component::{Component, Mutable, MutableBorrow};
use ankurah::error::RetrievalError;
use ankurah::property::PropertyError;
use ankurah::transaction::Transaction;
use ankurah::{BaseComponent, Context, EntityId, Ref, View};
use ankurah_commons::records::Ownership;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use written::Written;

mod written;

impl ProjectGraph {
    /// A transaction that makes and edits the project's records alone, but for the two writes
    /// [`ProjectTransaction`] names.
    pub fn begin(&self) -> ProjectTransaction {
        ProjectTransaction {
            trx: self.ctx.begin(),
            ctx: self.ctx.clone(),
            project: self.project,
            owner: self.owner.clone(),
            half_made: AtomicUsize::new(0),
            written: Mutex::default(),
            gate: self.gate.clone(),
        }
    }
}

/// A transaction in one project's graph: it makes only records that name the project, and edits
/// only the project's records, but for the two writes that reach a record of another project
/// ([`ProjectTransaction::take_in`], [`ProjectTransaction::rebind_of_any_project`]).
pub struct ProjectTransaction {
    trx: Transaction,
    /// The context the transaction began on, which binds a component before a record is changed
    /// through it ([`ProjectTransaction::edit_part`]), and reads whom the project belongs to.
    ctx: Context,
    project: EntityId,
    /// Whom the project belongs to, shared with the graph.
    owner: Owner,
    /// The creations in an owned project that were begun and not finished. Where the second step of
    /// one failed, or was dropped before its end, its record is in `trx` with its `Ownership` alone
    /// and must not be written. Where the first step did, `trx` holds nothing of the record, and the
    /// creation is counted all the same ([`ProjectTransaction::create`]).
    half_made: AtomicUsize,
    /// Each record that the transaction made, took in or changed, looked at again at the commit.
    written: Mutex<Vec<Written>>,
    /// The connection the commit is held to, where the graph's writes are held to one.
    gate: Option<WriteGate>,
}

impl ProjectTransaction {
    /// The project's record, for the `project` field of a record being made.
    pub fn project(&self) -> Ref<Project> {
        Ref::new(self.project)
    }

    /// Makes a record of `record`: one component that names its project, or a flat tuple of the
    /// record's components whose first does ([`NewRecord`]), which must be the transaction's project.
    /// The record's components are made in one event, and what it gives back changes each of them
    /// further in this transaction, in the order they were given.
    ///
    /// In a project that belongs to a person the record belongs to them too, whoever makes it: it
    /// carries `Ownership` from its first event, where the order of the components means nothing.
    /// Where the project's owner cannot be read, nothing is made. A creation in such a project that
    /// fails after that, or is dropped before its end, may leave its record half made, so the
    /// transaction is then refused at its commit ([`ProjectGraphError::HalfMade`]), also where the
    /// creation was refused at its first step, as by a policy, and left nothing.
    ///
    /// The record must still name the project, and belong to whom the project does, when the transaction is
    /// committed ([`ProjectTransaction::commit`]), whatever was done to it by what this gives back.
    pub async fn create<R: NewRecord>(&self, record: &R) -> Result<R::Mutables<'_>, ProjectGraphError> {
        let named = record.project_ref().id().map_err(PropertyError::from)?;
        if named != self.project {
            return Err(ProjectGraphError::OtherProject { named, bound: self.project });
        }
        let owner = self.owner.ask(&self.ctx, self.project).await?;
        let made = match owner {
            Some(owner) => self.create_for(owner, record).await?,
            None => self.trx.create(record).await?,
        };
        self.look_again_at(Written::into_project::<R::Own>(R::record(&made), owner));
        Ok(made)
    }

    /// Makes `record` in a project that belongs to `owner`, and counts the creation until it is done.
    async fn create_for<R: NewRecord>(
        &self,
        owner: EntityId,
        record: &R,
    ) -> Result<R::Mutables<'_>, ProjectGraphError> {
        // Counted before the first step, so that whatever `trx` may hold of the record is counted. A count
        // made after that step would miss nothing only while Ankurah's `create` attaches a record as the
        // last thing it does and waits nowhere after it, and what is committed is not to rest on that. A
        // creation refused at its first step is therefore counted too: the commit refuses too much there,
        // and never too little. Not taken back by a guard as the future ends: one that fails, or is dropped,
        // is to stay counted.
        self.half_made.fetch_add(1, Ordering::Relaxed);
        let made = create_owned_by(&self.trx, owner, record.clone()).await?;
        self.half_made.fetch_sub(1, Ordering::Relaxed);
        Ok(made)
    }

    /// Has the commit look at `record` again.
    fn look_again_at(&self, record: Written) {
        self.written.lock().unwrap_or_else(PoisonError::into_inner).push(record);
    }

    /// Takes the record `view` shows into the transaction's project, from whichever project it is
    /// in, and gives it to change further in this transaction: the one write that changes a
    /// record's project, which a task's move to another project makes for the task and what
    /// belongs to it (`task_move`), so that what one project grouped another groups, every id that
    /// names the record naming it still. A record of the project already is taken as it is. Every
    /// other change to a record of another project is refused ([`ProjectTransaction::edit`]), but
    /// the one [`ProjectTransaction::rebind_of_any_project`] makes.
    ///
    /// The record's `Ownership` stays as it is (`ownership`), so the record is taken only where it belongs to
    /// whom the project does, or both to no one, and is refused otherwise, before anything is staged
    /// ([`ProjectGraphError::NotItsProjectsOwner`]): it would stand in one person's project and belong to
    /// another. It waits, since the project's owner may still have to be read.
    #[cfg(feature = "native")]
    pub(crate) async fn take_in<'rec, 'trx: 'rec, V: InProjectView>(
        &'trx self,
        view: &V,
    ) -> Result<MutableBorrow<'rec, <V::Model as Component>::Mutable>, ProjectGraphError> {
        let owner = self.owner.ask(&self.ctx, self.project).await?;
        if super::ownership::read(&self.ctx, view.entity()).await? != owner {
            return Err(ProjectGraphError::NotItsProjectsOwner { record: view.id() });
        }
        let taken = self.trx.edit::<V::Model>(view.entity())?;
        V::name_project(&taken, &Ref::new(self.project))?;
        self.look_again_at(Written::into_project::<V::Model>(taken.entity().read(), owner));
        Ok(taken)
    }

    /// Binds the principal `principal`, of whichever project, to `subject`, in this transaction,
    /// and leaves it in its project: an exception to the rule that a transaction changes its own
    /// project's records alone ([`ProjectTransaction::edit`] refuses a record of another project),
    /// the only one beside [`ProjectTransaction::take_in`], made for one write, the move of a
    /// principal session's principals to its key at the first command that carries a conversation
    /// of the session with the key (`session_key::Recording::write`). A session's agents act in
    /// several projects, and their principals move to its key together with the records of its
    /// conversations, or not at all: where each project's move is a transaction of its own, a
    /// command cut off between two of them leaves a principal bound under a key that no record
    /// names, and nothing then leads from that principal to the conversation it was bound under.
    /// Nothing else may use it, and it changes the principal's subject alone.
    pub(crate) fn rebind_of_any_project(
        &self,
        principal: &PrincipalView,
        subject: &str,
    ) -> Result<(), ProjectGraphError> {
        self.trx.edit::<Principal>(principal.entity())?.subject()?.set(&Some(subject.to_string()))?;
        Ok(())
    }

    /// The record `view` shows, to change in this transaction through the component that names
    /// its project. A record of another project is refused
    /// ([`ProjectGraphError::OfAnotherProject`]).
    pub fn edit<'rec, 'trx: 'rec, V: InProjectView>(
        &'trx self,
        view: &V,
    ) -> Result<MutableBorrow<'rec, <V::Model as Component>::Mutable>, ProjectGraphError> {
        self.refuse_of_another_project(view)?;
        let edited = self.trx.edit::<V::Model>(view.entity())?;
        self.look_again_at(Written::changed(edited.entity().read(), view));
        Ok(edited)
    }

    /// The component `C` of the record `own` shows, to change in this transaction: a component
    /// other than the one that names the record's project is reached through the view that names
    /// it, which is checked, and the record changed is that view's own, so that no view of another
    /// record can stand in. A record of another project is refused as [`ProjectTransaction::edit`]
    /// refuses it, before anything is staged, and a component the record does not carry is not
    /// there to change (`RetrievalError::MissingComponent`). It waits, where `edit` does not: a
    /// node that has not used `C` yet, as one that read the record through its placement alone,
    /// binds it first, where the edit alone would be refused
    /// (`RetrievalError::UnboundDeclaration`). `Ownership` is not changed here, nor by any other write of a
    /// project's graph, and is refused before it is bound ([`ProjectGraphError::OwnershipIsTheProjects`]):
    /// a daemon's store has no definition of it, and gains none by the attempt.
    pub async fn edit_part<'rec, 'trx: 'rec, C: Component>(
        &'trx self,
        own: &impl InProjectView,
    ) -> Result<MutableBorrow<'rec, C::Mutable>, ProjectGraphError> {
        // By its label, since the node takes any component declared with that one for the Commons'.
        if C::descriptor().label == Ownership::descriptor().label {
            return Err(ProjectGraphError::OwnershipIsTheProjects { record: own.id() });
        }
        // Looked at after the wait, so that a record moved to another project meanwhile is refused.
        self.ctx.resolve_model_id::<C>().await.map_err(RetrievalError::from)?;
        self.refuse_of_another_project(own)?;
        let edited = self.trx.edit::<C>(own.entity())?;
        self.look_again_at(Written::changed(edited.entity().read(), own));
        Ok(edited)
    }

    /// Refuses a record of another project.
    fn refuse_of_another_project(&self, view: &impl InProjectView) -> Result<(), ProjectGraphError> {
        match view.project_id()? {
            project if project == self.project => Ok(()),
            project => Err(ProjectGraphError::OfAnotherProject { record: view.id(), project }),
        }
    }

    /// Writes what the transaction made and changed, all of it or nothing. One in
    /// which a creation in an owned project did not finish is rolled back ([`ProjectGraphError::HalfMade`]),
    /// and so is one that would write a record that no longer names the project
    /// ([`ProjectGraphError::OtherProject`]), or whose owner is not the project's or was changed
    /// ([`ProjectGraphError::NotItsProjectsOwner`]). Where the graph's writes are held to a connection
    /// ([`ProjectGraph::with_write_gate`]), one begun while none is up is rolled back too, as is every
    /// one once those writes have stopped, and one during which the connection was lost is reported so,
    /// whatever became of it.
    pub async fn commit(self) -> Result<(), ProjectGraphError> {
        let half_made = self.half_made.into_inner();
        if half_made > 0 {
            self.trx.rollback();
            return Err(ProjectGraphError::HalfMade(half_made));
        }
        let written = self.written.into_inner().unwrap_or_else(PoisonError::into_inner);
        if let Err(refused) = written::hold(&written, &self.ctx, self.project).await {
            self.trx.rollback();
            return Err(refused);
        }
        write_gate::commit(self.gate.as_ref(), self.trx).await
    }
}
