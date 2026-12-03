//! Who owns a project's records on a node shared by several people, such as a hosted server's,
//! whose access policy lets a person read and write only the records that carry the Commons'
//! `Ownership` naming them. A project made for a person carries it ([`ProjectGraph::create_owned`]),
//! and so does every record a transaction makes in the project: its owner is the project's, never
//! the writer's, so what the server writes in a person's project for them, such as a
//! notification, is theirs too. A project with no owner, as every project of a daemon's store is,
//! gives its records none, and they are made as they always were.
//!
//! An owned record is begun as an `Ownership` and given its own components after it: a node under
//! an access policy checks a record against the one component it is begun with, before any other is
//! added, and in such a policy only `Ownership`'s rule admits a person's write.

use super::{ProjectGraph, ProjectGraphError, ProjectTransaction};
use crate::model::{Project, ProjectView};
use ankurah::entity::LocalTrxEntity;
use ankurah::error::RetrievalError;
use ankurah::model::{Model, Mutable, MutableBorrow};
use ankurah::transaction::Transaction;
use ankurah::{Context, EntityId, ModelId, Ref, View};
use ankurah_commons::records::{Ownership, OwnershipView};
use std::sync::{Arc, OnceLock};
use uuid::Uuid;

impl ProjectGraph {
    /// The graph of a new project, `uuid`, named `name`, whose record carries `Ownership` naming
    /// `owner`: a person's record (the Commons' `identity::Principal`), the subject a hosted
    /// server's tokens name. `uuid` is the caller's to mint: no project the store holds is looked
    /// for by it.
    pub async fn create_owned(
        ctx: Context,
        uuid: Uuid,
        name: &str,
        owner: EntityId,
    ) -> Result<ProjectGraph, ProjectGraphError> {
        let component = ctx.resolve_model_id::<Project>().await.map_err(RetrievalError::from)?;
        let trx = ctx.begin();
        let made = Project { uuid: uuid.to_string(), name: name.to_string() };
        let project = begin_owned(&trx, owner, &made, component).await?.id();
        trx.commit().await?;
        Ok(ProjectGraph { ctx, project, owner: Arc::new(OnceLock::from(Some(owner))), gate: None })
    }
}

impl ProjectTransaction {
    /// Makes a record of `model`, begun as the `Ownership` of the project's owner when it has one.
    pub(super) async fn create_record<'rec, 'trx: 'rec, M: Model>(
        &'trx self,
        model: &M,
    ) -> Result<MutableBorrow<'rec, M::Mutable>, ProjectGraphError> {
        let Some(owner) = self.owner().await? else { return Ok(self.trx.create(model).await?) };
        let component = self.ctx.resolve_model_id::<M>().await.map_err(RetrievalError::from)?;
        let lent = self.owned.push(begin_owned(&self.trx, owner, model, component).await?);
        Ok(MutableBorrow::new(&self.owned[lent])?)
    }

    /// The project's owner, none for a project with no owner: read from the project's record the
    /// first time one of its graph's transactions makes a record, and kept for the graph's later
    /// ones, since a project's owner does not change. A project's record the context cannot read
    /// is refused, never taken for one with no owner. A client's node that has lost the node that
    /// keeps the records reads the copy it holds, so that it writes while it is away as it always
    /// has.
    async fn owner(&self) -> Result<Option<EntityId>, ProjectGraphError> {
        if let Some(known) = self.owner.get() {
            return Ok(*known);
        }
        // Bound before the project's record is read through it.
        self.ctx.resolve_model_id::<Ownership>().await.map_err(RetrievalError::from)?;
        let project: ProjectView = self.ctx.get_cached(self.project).await?;
        let read = match OwnershipView::from_entity(project.entity().clone()) {
            Ok(ownership) => Some(*ownership.owner()?),
            Err(RetrievalError::MissingComponent { .. }) => None,
            Err(e) => return Err(e.into()),
        };
        Ok(*self.owner.get_or_init(|| read))
    }
}

/// Begins in `trx` a record owned by `owner` and gives it `model`, whose definition on the node
/// is `component`. The record's id is not yet asked for, so the event that makes it carries every
/// component it is given until then.
async fn begin_owned<M: Model>(
    trx: &Transaction,
    owner: EntityId,
    model: &M,
    component: ModelId,
) -> Result<LocalTrxEntity, ProjectGraphError> {
    let owned = trx.create(&Ownership { owner: Ref::new(owner) }).await?;
    let record = Mutable::entity(&*owned).clone();
    model.initialize_new_entity(&record, component, record.system_epoch())?;
    Ok(record)
}
