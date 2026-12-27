//! How a message is written: what makes one ([`create`]), what replaces its text ([`edit`]) and what
//! resolves it or makes it active again ([`set_status`]). Every message fwd makes, a post's, a reply's
//! or the comment that records a move, is made by the one function, so that none lacks what a reader
//! of messages asks for and each tells whom its text names (`mention`). Who may write or change one,
//! and what a text's references name, is decided before, by the operation that calls these
//! (`ops::post_message`, `ops::edit_message`, `ops::resolve_message`).

mod mention;

pub use mention::{mention_ordinal, EDITED_KEY};

use crate::model::*;
use crate::project_graph::{ProjectGraph, ProjectTransaction};
use ankurah::property::{Json, Ref};
use ankurah::EntityId;
use anyhow::Result;
use mention::{write_mentions, WrittenBy};
use serde_json::{json, Value};

/// A message to be made ([`create`]).
pub(crate) struct NewMessage<'a> {
    pub(crate) author: EntityId,
    /// Its text as it is stored, each reference in it as `[[<full id>]]`.
    pub(crate) text: String,
    /// What the text's references name, in the order the text places them.
    pub(crate) named: &'a [EntityId],
    pub(crate) priority: MessagePriority,
    pub(crate) task: Option<EntityId>,
    pub(crate) anchor: Option<EntityId>,
    pub(crate) scope: Option<EntityId>,
    pub(crate) decision: Option<EntityId>,
    /// The message it answers, and the first message of the thread that one is in.
    pub(crate) reply_to: Option<EntityId>,
    pub(crate) thread: Option<EntityId>,
    /// A JSON object: whom it asks, among the rest (`MessageRouting::context`).
    pub(crate) context: Value,
}

impl<'a> NewMessage<'a> {
    /// A comment by `author` that asks no one, answers nothing and is on nothing: what the comment that
    /// records a move is made from, which says besides what it is on.
    pub(crate) fn comment(author: EntityId, text: String, named: &'a [EntityId]) -> NewMessage<'a> {
        NewMessage {
            author,
            text,
            named,
            priority: MessagePriority::Next,
            task: None,
            anchor: None,
            scope: None,
            decision: None,
            reply_to: None,
            thread: None,
            context: json!({}),
        }
    }
}

/// Makes `message` in `trx`, in the transaction's project, as one written at `at`, with a `mention`
/// relation to each thing its text names. The message's id.
pub(crate) async fn create(trx: &ProjectTransaction, message: NewMessage<'_>, at: i64) -> Result<EntityId> {
    let NewMessage { author, text, named, .. } = message;
    let id = trx
        .create(&MessageRouting {
            project: trx.project(),
            author: Ref::new(author),
            created: at,
            content: text,
            priority: message.priority,
            status: MessageStatus::Active,
            task: message.task.map(Ref::new),
            anchor: message.anchor.map(Ref::new),
            scope: message.scope.map(Ref::new),
            decision: message.decision.map(Ref::new),
            reply_to: message.reply_to.map(Ref::new),
            thread: message.thread.map(Ref::new),
            context: Json::new(message.context),
            resolved_by: None,
            resolved: None,
            edited: None,
            edited_by: None,
        })
        .await?
        .id();
    write_mentions(trx, author, id, named, WrittenBy::Post, at).await?;
    Ok(id)
}

/// Replaces the text of the message `message` shows, one of `graph`'s project, with `text`, as `by`,
/// in one transaction with who edited it and when and with the `mention` relations that `named`, what
/// the new text's references name, asks for.
pub(crate) async fn edit(
    graph: &ProjectGraph,
    message: &MessageRoutingView,
    by: EntityId,
    text: &str,
    named: &[EntityId],
) -> Result<()> {
    let before = graph.relations_from(message.id(), Some(RelationKind::Mention)).await?;
    let at = crate::now_ms();
    let trx = graph.begin();
    let m = trx.edit(message)?;
    m.content()?.replace(text)?;
    m.edited()?.set(&Some(at))?;
    m.edited_by()?.set(&Some(Ref::new(by)))?;
    write_mentions(&trx, by, message.id(), named, WrittenBy::Edit { before }, at).await?;
    Ok(trx.commit().await?)
}

/// Moves the message `message` shows to `status` in `trx`: resolved, with `by` and the time `at` as who
/// resolved it and when, or back to active, forgetting both.
pub(crate) fn set_status(
    trx: &ProjectTransaction,
    message: &MessageRoutingView,
    status: MessageStatus,
    by: EntityId,
    at: i64,
) -> Result<()> {
    let m = trx.edit(message)?;
    let resolved = status == MessageStatus::Resolved;
    m.status()?.set(&status)?;
    m.resolved_by()?.set(&resolved.then(|| Ref::new(by)))?;
    m.resolved()?.set(&resolved.then_some(at))?;
    Ok(())
}
