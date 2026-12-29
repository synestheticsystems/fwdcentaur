//! What a transaction looks at again at its commit: each record it made, took in or changed, and what the
//! record is held to there. The graph gives out the engine's own borrows, by which whoever holds one can
//! name another project on the record, or give it components, after the graph looked at it.

use crate::project_graph::ownership::{carries, owner_of};
use crate::project_graph::{InProject, InProjectView, ProjectGraphError};
use ankurah::error::RetrievalError;
use ankurah::{Context, Entity, EntityId};
use ankurah_commons::records::Ownership;

/// A record that a transaction writes. It must name the transaction's project when it is written, and
/// belong to whom it is held to.
pub(super) struct Written {
    /// The record as the transaction has it, with every change made so far.
    record: Entity,
    /// Reads the project the record names, by the component that names it.
    project_of: fn(&Entity, &Context) -> Result<EntityId, ProjectGraphError>,
    held_to: HeldTo,
}

/// Whom a record must belong to when it is written.
enum HeldTo {
    /// The project's owner, or no one where the project has none: for a record that was made in the project
    /// or taken into it.
    TheProjectsOwner(Option<EntityId>),
    /// Whom it belongs to in this record, the one the change was begun from: for a record that was changed,
    /// whose project's owner nothing has asked for.
    WhomeverItBelongedTo(Entity),
}

impl Written {
    /// `record`, made in or taken into a project of `owner`'s, which names its project by `C`.
    pub(super) fn into_project<C: InProject>(record: Entity, owner: Option<EntityId>) -> Written {
        Written { record, project_of: project_of::<C>, held_to: HeldTo::TheProjectsOwner(owner) }
    }

    /// `record`, changed from what `before` shows.
    pub(super) fn changed<V: InProjectView>(record: Entity, before: &V) -> Written {
        let held_to = HeldTo::WhomeverItBelongedTo(before.entity().clone());
        Written { record, project_of: project_of::<V::Model>, held_to }
    }

    /// Refuses the record unless it names `project` and belongs to whom it is held to.
    fn hold(&self, ctx: &Context, project: EntityId) -> Result<(), ProjectGraphError> {
        let named = (self.project_of)(&self.record, ctx)?;
        if named != project {
            return Err(ProjectGraphError::OtherProject { named, bound: project });
        }
        let holds = match &self.held_to {
            HeldTo::TheProjectsOwner(Some(owner)) => owner_of(ctx, &self.record)? == Some(*owner),
            HeldTo::WhomeverItBelongedTo(before) if carries(before)? => {
                owner_of(ctx, &self.record)? == owner_of(ctx, before)?
            }
            // Of no one's: that it carries the component is enough, and nothing binds it to read whose.
            HeldTo::TheProjectsOwner(None) | HeldTo::WhomeverItBelongedTo(_) => !carries(&self.record)?,
        };
        if holds {
            Ok(())
        } else {
            Err(ProjectGraphError::NotItsProjectsOwner { record: self.record.id() })
        }
    }
}

/// Refuses the first of `written` that does not name `project`, or does not belong to whom it is held to.
/// `Ownership` is bound first where a changed record carried it already, since the node may not have read
/// one yet, and the look at the records then waits for nothing, so that none changes under it.
pub(super) async fn hold(written: &[Written], ctx: &Context, project: EntityId) -> Result<(), ProjectGraphError> {
    for Written { held_to, .. } in written {
        if let HeldTo::WhomeverItBelongedTo(before) = held_to {
            if carries(before)? {
                ctx.resolve_model_id::<Ownership>().await.map_err(RetrievalError::from)?;
                break;
            }
        }
    }
    written.iter().try_for_each(|record| record.hold(ctx, project))
}

/// The project that `record` names by `C`.
fn project_of<C: InProject>(record: &Entity, ctx: &Context) -> Result<EntityId, ProjectGraphError> {
    Ok(C::project_of(&record.cast::<C::View>(ctx)?)?)
}
