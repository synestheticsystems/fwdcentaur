//! Whose a project's records are, on a node that a server shares among people. The Commons'
//! `Ownership` on a record names the person it belongs to, and the server's access policy lets a
//! person read and write a record by it. A project made for a person carries it
//! ([`ProjectGraph::create_owned`]), and so does every record made in the project
//! ([`ProjectTransaction::create`](super::ProjectTransaction::create)): the owner is the project's,
//! not the writer's, so what a server writes there for a person is theirs too. A project without an
//! owner, as every one of a daemon's is, never meets `Ownership`: its record is asked whether it
//! carries the component by the id the build has for it, which binds nothing on the node, and only a
//! record that says yes has it bound and read.

use super::{ProjectGraph, ProjectGraphError};
use crate::model::{Project, ProjectView};
use crate::signed_in;
use ankurah::component::Components;
use ankurah::error::RetrievalError;
use ankurah::property::PropertyError;
use ankurah::transaction::Transaction;
use ankurah::{BaseComponent, ComponentId, Context, Entity, EntityId, Ref, View};
use ankurah_commons::records::{Ownership, OwnershipView};
use std::sync::{Arc, OnceLock};
use uuid::Uuid;

#[cfg(all(test, feature = "native"))]
mod tests;

impl ProjectGraph {
    /// The graph of a new project, `uuid`, named `name`, that belongs to `owner`, a person's record (the
    /// Commons' `identity::Principal`), and has that person's principal in it (`signed_in`), made with
    /// `handle` and `display_name`. The caller mints `uuid`: no project of the store is looked for by it.
    ///
    /// The project and the principal are written in one transaction, so that no client finds the project
    /// without the principal and makes one too: a person with two is refused in the project
    /// ([`signed_in::ensure_principal`]), also where only a request that was cut off lay between the writes.
    pub async fn create_owned(
        ctx: Context,
        uuid: Uuid,
        name: &str,
        owner: EntityId,
        handle: &str,
        display_name: &str,
    ) -> Result<ProjectGraph, ProjectGraphError> {
        let trx = ctx.begin();
        let project = Project { uuid: uuid.to_string(), name: name.to_string() };
        let project = create_owned_by(&trx, owner, project).await?.id();
        let principal = signed_in::new_principal(Ref::new(project), &owner.to_base64(), handle, display_name);
        create_owned_by(&trx, owner, principal).await?;
        trx.commit().await?;
        Ok(Self::bound(ctx, project, Owner::person(owner)))
    }
}

/// Whom a project belongs to: not known, no one, or one person. Only a project's record that was
/// written or read says which of the last two, so a read that fails leaves it not known, and the next
/// one who asks reads again. A graph and its clones share it; the graph of another project has one of its
/// own.
///
/// Once known it is kept for the graph's life. That rests on a project keeping the owner it was made with:
/// no write of a project's graph changes whose a record is
/// ([`ProjectTransaction::edit_part`](super::ProjectTransaction::edit_part)), and the policy of a shared node
/// lets no person give a record away, or take one. It does not hold against a privileged context, which no
/// policy limits: by a transaction of its own, past the graph, that can give a project another owner, or an
/// owner where it had none. Nothing here notices. The project's graphs that knew the owner, and their clones,
/// then go on making records for the one they know, or for no one, until each is got anew; so whoever
/// changes a project's owner in that way must first see that no graph of it is in use.
#[derive(Clone)]
pub(super) struct Owner(Arc<OnceLock<Option<EntityId>>>);

impl Owner {
    pub(super) fn not_known() -> Owner {
        Owner(Arc::default())
    }

    pub(super) fn no_one() -> Owner {
        Owner(Arc::new(OnceLock::from(None)))
    }

    fn person(owner: EntityId) -> Owner {
        Owner(Arc::new(OnceLock::from(Some(owner))))
    }

    /// The owner that `project`, a record already read, names. One that cannot be read is not known
    /// yet: whoever only reads the project needs none, and the first to make a record in it asks again
    /// and is told what failed.
    pub(super) async fn of_record(ctx: &Context, project: &ProjectView) -> Owner {
        match read(ctx, project.entity()).await {
            Ok(owner) => Owner(Arc::new(OnceLock::from(owner))),
            Err(_) => Owner::not_known(),
        }
    }

    /// The owner of the project whose record is `project`, read from the record where it is not known.
    /// A client whose host is away reads its own copy, so that it still writes.
    pub(super) async fn ask(&self, ctx: &Context, project: EntityId) -> Result<Option<EntityId>, ProjectGraphError> {
        let Owner(known) = self;
        if let Some(owner) = known.get() {
            return Ok(*owner);
        }
        let owner = read(ctx, ctx.get_cached::<Project>(project).await?.entity()).await?;
        Ok(*known.get_or_init(|| owner))
    }
}

/// Whether `record` carries `Ownership`, asked by the id the build has for the component, which binds nothing.
pub(super) fn carries(record: &Entity) -> Result<bool, ProjectGraphError> {
    let ownership = Ownership::descriptor().explicit_id.ok_or(ProjectGraphError::OwnershipWithoutId)?;
    Ok(record.has_membership(&ComponentId::EntityId(ownership)))
}

/// The person that `record` names as its owner; none where it carries no `Ownership`. The node must have bound
/// the component where it does.
pub(super) fn owner_of(ctx: &Context, record: &Entity) -> Result<Option<EntityId>, ProjectGraphError> {
    if !carries(record)? {
        return Ok(None);
    }
    Ok(Some(record.cast::<OwnershipView>(ctx)?.owner()?.id().map_err(PropertyError::from)?))
}

/// [`owner_of`], on a node that may not have bound `Ownership`. Binding the component may write its definition
/// to the node, so it is bound only where the record carries it.
pub(super) async fn read(ctx: &Context, record: &Entity) -> Result<Option<EntityId>, ProjectGraphError> {
    if carries(record)? {
        ctx.resolve_model_id::<Ownership>().await.map_err(RetrievalError::from)?;
    }
    owner_of(ctx, record)
}

/// Creates in `trx` a record of `components` that belongs to `owner`. The record carries `Ownership` from its
/// first event, by which the policy checks it. That it is begun as `Ownership` and given the others
/// after means nothing; what matters is that nothing here asks for its id, since that closes the
/// event.
pub(super) async fn create_owned_by<R: Components>(
    trx: &Transaction,
    owner: EntityId,
    components: R,
) -> Result<R::Mutables<'_>, ProjectGraphError> {
    Ok(trx.create(&Ownership { owner: Ref::new(owner) }).await?.add_components(components).await?)
}
