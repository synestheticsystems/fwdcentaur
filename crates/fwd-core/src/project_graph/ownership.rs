//! Who owns a project's records on a node shared by several people, such as a hosted server's,
//! whose access policy lets a person read and write only the records that carry the Commons'
//! `Ownership` naming them. A project made for a person carries it ([`ProjectGraph::create_owned`]).
//! A project with no owner, as every project of a daemon's store is, carries none.
//!
//! An owned record is begun as an `Ownership` and given its own components after it: a node under
//! an access policy checks a record against the one component it is begun with, before any other is
//! added, and in such a policy only `Ownership`'s rule admits a person's write.

use super::{ProjectGraph, ProjectGraphError};
use crate::model::Project;
use ankurah::entity::LocalTrxEntity;
use ankurah::error::RetrievalError;
use ankurah::model::{Model, Mutable};
use ankurah::transaction::Transaction;
use ankurah::{Context, EntityId, ModelId, Ref};
use ankurah_commons::records::Ownership;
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
        Ok(Self::bound(ctx, project))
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
