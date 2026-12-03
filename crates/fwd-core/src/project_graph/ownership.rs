//! Who owns a project's records on a node shared by several people, such as a hosted server's,
//! whose access policy lets a person read and write only the records that carry the Commons'
//! `Ownership` naming them. A project made for a person carries it ([`ProjectGraph::create_owned`]).
//! A project with no owner, as every project of a daemon's store is, carries none.

use super::{ProjectGraph, ProjectGraphError};
use crate::model::Project;
use ankurah::error::RetrievalError;
use ankurah::model::{Model, Mutable};
use ankurah::{Context, EntityId, Ref};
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
        // Bound before the record is made, so that nothing that can fail comes between making the
        // record and giving it its owner.
        let ownership = ctx.resolve_model_id::<Ownership>().await.map_err(RetrievalError::from)?;
        let trx = ctx.begin();
        let project = {
            let made = trx.create(&Project { uuid: uuid.to_string(), name: name.to_string() }).await?;
            let record = Mutable::entity(&*made);
            Ownership { owner: Ref::new(owner) }.initialize_new_entity(record, ownership, record.system_epoch())?;
            made.id()
        };
        trx.commit().await?;
        Ok(Self::bound(ctx, project))
    }
}
