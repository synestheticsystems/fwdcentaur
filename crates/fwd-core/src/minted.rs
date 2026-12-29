//! The Commons' components that fwd's operations write (`intentions`, `memories`, `messages`,
//! `ops::create_scope`, `ops::create_decision`, `ops::create_task`, `ops::ensure_repo`), which a
//! durable node binds before anyone joins it (`durable::open`).
//!
//! Each is minted: its definition comes with the Commons, and a node installs it at its own first use
//! of the component. Where a client is the first in a store to use one, the definition stays in the
//! client's node and never reaches the daemon with the record. The daemon, as it stores the record,
//! then waits one second for the name of each component and each property it lacks, so that the first
//! intention recorded in a store takes its writer twenty-four seconds, and it names their tables and
//! columns by ids (seen in Ankurah 0.10.2). fwd's own components are not minted, and a client
//! registers them with the daemon.

use ankurah::error::RetrievalError;
use ankurah::Context;
use ankurah_commons::cognition::Intention;
use ankurah_commons::git::Repository;
use ankurah_commons::messaging::Message;
use ankurah_commons::records::{
    AcceptanceCriteria, Attribution, Closed, Created, Description, Edited, Labels, Priority, Reason, Title,
};
use ankurah_commons::text::Quotation;

/// Binds each of them on `ctx`'s node, which installs the definitions its store lacks; a store that
/// has them is left as it is. Every component of the Commons that an operation writes is named here,
/// one that a record gains later in its life among them.
pub(crate) async fn bind(ctx: &Context) -> Result<(), RetrievalError> {
    // An intention as it is made, whose `Title` a scope and a decision have too, what its first
    // rewording adds, and what its end does.
    ctx.resolve_model_id::<Intention>().await?;
    ctx.resolve_model_id::<Title>().await?;
    ctx.resolve_model_id::<Description>().await?;
    ctx.resolve_model_id::<Created>().await?;
    ctx.resolve_model_id::<Edited>().await?;
    ctx.resolve_model_id::<Closed>().await?;
    // The quotation of its words, and whose they are where someone else wrote them down.
    ctx.resolve_model_id::<Quotation>().await?;
    ctx.resolve_model_id::<Attribution>().await?;
    // What a task carries beside its title and its description, and a memory its `Reason`.
    ctx.resolve_model_id::<Reason>().await?;
    ctx.resolve_model_id::<AcceptanceCriteria>().await?;
    ctx.resolve_model_id::<Priority>().await?;
    ctx.resolve_model_id::<Labels>().await?;
    // What a message says and what it answers, beside its `Created`, `Edited` and `Closed`.
    ctx.resolve_model_id::<Message>().await?;
    // A repository that code is anchored in.
    ctx.resolve_model_id::<Repository>().await?;
    Ok(())
}
