//! The writes of a project's graph: each is made in a transaction that makes and changes that
//! project's records alone, but for the two that [`ProjectTransaction`] names.

use super::{InProjectView, NewRecord, ProjectGraph, ProjectGraphError};
use crate::model::*;
use ankurah::component::{Component, MutableBorrow};
use ankurah::error::RetrievalError;
use ankurah::property::PropertyError;
use ankurah::transaction::Transaction;
use ankurah::{Context, EntityId, Ref, View};

impl ProjectGraph {
    /// A transaction that makes and edits the project's records alone, but for the two writes
    /// [`ProjectTransaction`] names.
    pub fn begin(&self) -> ProjectTransaction {
        ProjectTransaction { trx: self.ctx.begin(), ctx: self.ctx.clone(), project: self.project }
    }
}

/// A transaction in one project's graph: it makes only records that name the project, and edits
/// only the project's records, but for the two writes that reach a record of another project
/// ([`ProjectTransaction::take_in`], [`ProjectTransaction::rebind_of_any_project`]).
pub struct ProjectTransaction {
    trx: Transaction,
    /// The context the transaction began on, which binds a component before a record is changed
    /// through it ([`ProjectTransaction::edit_part`]).
    ctx: Context,
    project: EntityId,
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
    pub async fn create<R: NewRecord>(&self, record: &R) -> Result<R::Mutables<'_>, ProjectGraphError> {
        let named = record.project_ref().id().map_err(PropertyError::from)?;
        if named != self.project {
            return Err(ProjectGraphError::OtherProject { named, bound: self.project });
        }
        Ok(self.trx.create(record).await?)
    }

    /// Takes the record `view` shows into the transaction's project, from whichever project it is
    /// in, and gives it to change further in this transaction: the one write that changes a
    /// record's project, which a task's move to another project makes for the task and what
    /// belongs to it (`task_move`), so that what one project grouped another groups, every id that
    /// names the record naming it still. A record of the project already is taken as it is. Every
    /// other change to a record of another project is refused ([`ProjectTransaction::edit`]), but
    /// the one [`ProjectTransaction::rebind_of_any_project`] makes.
    #[cfg(feature = "native")]
    pub(crate) fn take_in<'rec, 'trx: 'rec, V: InProjectView>(
        &'trx self,
        view: &V,
    ) -> Result<MutableBorrow<'rec, <V::Model as Component>::Mutable>, ProjectGraphError> {
        let taken = self.trx.edit::<V::Model>(view.entity())?;
        V::name_project(&taken, &Ref::new(self.project))?;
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
        Ok(self.trx.edit::<V::Model>(view.entity())?)
    }

    /// The component `C` of the record `own` shows, to change in this transaction: a component
    /// other than the one that names the record's project is reached through the view that names
    /// it, which is checked, and the record changed is that view's own, so that no view of another
    /// record can stand in. A record of another project is refused as [`ProjectTransaction::edit`]
    /// refuses it, before anything is staged, and a component the record does not carry is not
    /// there to change (`RetrievalError::MissingComponent`). It waits, where `edit` does not: what
    /// the store lacks of `C`'s declaration, as a store an older build made lacks a property added
    /// since, is registered first, where the edit alone would refuse the record
    /// (`RetrievalError::UnboundDeclaration`).
    pub async fn edit_part<'rec, 'trx: 'rec, C: Component>(
        &'trx self,
        own: &impl InProjectView,
    ) -> Result<MutableBorrow<'rec, C::Mutable>, ProjectGraphError> {
        // Looked at after the wait, so that a record moved to another project meanwhile is refused.
        self.ctx.resolve_model_id::<C>().await.map_err(RetrievalError::from)?;
        self.refuse_of_another_project(own)?;
        Ok(self.trx.edit::<C>(own.entity())?)
    }

    /// Refuses a record of another project.
    fn refuse_of_another_project(&self, view: &impl InProjectView) -> Result<(), ProjectGraphError> {
        match view.project_id()? {
            project if project == self.project => Ok(()),
            project => Err(ProjectGraphError::OfAnotherProject { record: view.id(), project }),
        }
    }

    pub async fn commit(self) -> Result<(), ProjectGraphError> {
        Ok(self.trx.commit().await?)
    }
}
