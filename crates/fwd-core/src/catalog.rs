//! The models fwd makes and reads records of, which a node is bound to before any client writes:
//! a Commons component names a mint of its definitions, which Ankurah installs at the component's
//! first use on a node, and a synchronous edit, which installs nothing, fails to bind a component
//! not yet installed. On a node under an access policy, a rule for a model binds to the first
//! definition registered under the model's label, so the node's root context binds fwd's before
//! a client can bring one of its own.

use crate::model::{
    CodeAnchor, Decision, FormerId, Message, Migrated, Notification, Placement, Principal, Project, Relation, Scope,
    Task,
};
use ankurah::core::schema::registration::RegistrationError;
use ankurah::Context;
use ankurah_commons::cognition::Intention;
use ankurah_commons::git::Repository;
use ankurah_commons::graph::EdgeKind;
use ankurah_commons::records::{Attribution, Closed, Created, Edited, Ownership};
use ankurah_commons::text::Quotation;

/// Binds the node `ctx` is a context on to every model fwd uses, its own and the Commons', and
/// installs the mints of the Commons' among them, the kinds of edge included. Binding a model the
/// node holds already changes nothing.
#[expect(
    clippy::result_large_err,
    reason = "Ankurah's own error, returned once while a node opens, where its size costs nothing"
)]
pub async fn bind_all(ctx: &Context) -> Result<(), RegistrationError> {
    // The scope's fields before D108 (`model::before_d108`) are left out: only `fwd admin migrate`
    // declares them, to clear them from stores written before then.
    ctx.resolve_model_id::<Project>().await?;
    ctx.resolve_model_id::<Principal>().await?;
    ctx.resolve_model_id::<Task>().await?;
    ctx.resolve_model_id::<Relation>().await?;
    ctx.resolve_model_id::<CodeAnchor>().await?;
    ctx.resolve_model_id::<Message>().await?;
    ctx.resolve_model_id::<Notification>().await?;
    ctx.resolve_model_id::<Scope>().await?;
    ctx.resolve_model_id::<Decision>().await?;
    ctx.resolve_model_id::<Placement>().await?;
    ctx.resolve_model_id::<Migrated>().await?;
    ctx.resolve_model_id::<FormerId>().await?;
    ctx.resolve_model_id::<Intention>().await?;
    ctx.resolve_model_id::<Created>().await?;
    ctx.resolve_model_id::<Edited>().await?;
    ctx.resolve_model_id::<Closed>().await?;
    ctx.resolve_model_id::<Attribution>().await?;
    ctx.resolve_model_id::<Quotation>().await?;
    ctx.resolve_model_id::<Repository>().await?;
    ctx.resolve_model_id::<EdgeKind>().await?;
    ctx.resolve_model_id::<Ownership>().await?;
    Ok(())
}
