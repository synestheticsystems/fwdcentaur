//! Messages: a comment, a question, a reply, a forward, or the comment that records why something
//! moved. Free text, durable, visible, with a status; some ask a question or make a proposal, which is
//! the writer's choice and not a type.
//!
//! Each is one entity, which carries four components from its making, whatever it says: fwd's
//! `Placement`, which names its project; the Commons' `Message`, what it says and what it answers, and
//! `Created`, who wrote it and when; and fwd's own `MessageRouting`, what it is about, whom it asks and
//! whether it is still open. A read hands out the views of the four, `(PlacementView, MessageParts)`,
//! and finds no message that lacks one of them, so every message fwd makes is made by [`create`].
//!
//! A message carries more once there is something for it to say (`crate::lifecycle`): the Commons'
//! `Edited` from its first edit on, and `Closed` from its first resolving on; and one that a migration
//! made carries its mark (`migrated`). No read of whole messages names one of these, since it would
//! find no other message: each is read from the message it may be on, through
//! `ProjectGraph::component_of`.
//!
//! What replaces a message's text ([`edit`]), what resolves it or makes it active again
//! ([`set_status`]) and what says anew how soon it wants an answer ([`set_priority`]) stand here too.
//! Who may write or change one, and what a text's references name, is decided before, by the operation
//! that calls these (`ops::post_message`, `ops::edit_message`, `ops::resolve_message`,
//! `question_priority::set`); only what the text that two edits made at once come to names is read here.

mod mention;
pub mod migrated;
mod replies;

pub(crate) use mention::write_mentions_of_new;
pub use mention::{mention_ordinal, EDITED_KEY};
pub(crate) use replies::{replies_to_any, Reply};

use crate::lifecycle;
use crate::model::*;
use crate::ops;
use crate::project_graph::{Followed, ProjectGraph, ProjectTransaction};
use crate::references;
use ankurah::error::RetrievalError;
use ankurah::property::{PropertyAccessError, PropertyError, Ref};
use ankurah::EntityId;
use ankurah_commons::messaging::{Message, MessageView};
use ankurah_commons::records::{CreatedView, EditedView};
use anyhow::{Context, Result};
use mention::{write_mentions, WrittenBy};
use serde_json::{json, Value};

/// The components every message carries beside its placement, which a read takes it by.
pub type MessageParts = (MessageView, CreatedView, MessageRoutingView);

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
/// relation to each thing its text names. The message's id. Its four components are given in the one
/// creation, before its id is asked for, which settles the event that makes it.
pub(crate) async fn create(trx: &ProjectTransaction, message: NewMessage<'_>, at: i64) -> Result<EntityId> {
    let said = Message {
        content: message.text,
        reply_to: message.reply_to.map(Ref::new),
        thread: message.thread.map(Ref::new),
    };
    let routing = MessageRouting {
        priority: message.priority,
        status: MessageStatus::Active,
        task: message.task.map(Ref::new),
        anchor: message.anchor.map(Ref::new),
        scope: message.scope.map(Ref::new),
        decision: message.decision.map(Ref::new),
        context: stored_json(message.context),
    };
    let written = lifecycle::created(message.author, at);
    let (made, ..) = trx.create(&(Placement { project: trx.project() }, said, written, routing)).await?;
    let id = made.id();
    write_mentions_of_new(trx, message.author, id, message.named, at).await?;
    Ok(id)
}

/// When the message `written` says it was, in milliseconds since the Unix epoch, as fwd's own times are.
pub fn written_at(written: &CreatedView) -> Result<i64, PropertyAccessError> {
    Ok(written.created()?.unix_millis())
}

/// When a message's text was last changed, in milliseconds since the Unix epoch, and by whom: its author,
/// or an agent that succeeded its author, by whose name a reader knows whose words the text holds now. No
/// one is named on a message last edited before 2026-09-30, when only its author edited one.
pub type LastEdit = (i64, Option<EntityId>);

/// The last edit of a message, as its `Edited` says.
pub fn last_edit(edited: &EditedView) -> Result<LastEdit, PropertyAccessError> {
    let by = edited.by()?.map(|by| by.id().map_err(PropertyError::from)).transpose()?;
    Ok((edited.edited()?.unix_millis(), by))
}

/// The last edit of a message, by `look`, what looking on the message itself for its `Edited` gave, as the
/// page looks while it draws and cannot wait for a read. None only where the message carries no `Edited`,
/// and so was never edited: any other look that failed, and an edit that does not read, is an error, so
/// that no reader takes an edited message for one never edited.
pub fn last_edit_found(look: Result<EditedView, RetrievalError>) -> Result<Option<LastEdit>, PropertyAccessError> {
    match look {
        Ok(edited) => last_edit(&edited).map(Some),
        Err(RetrievalError::MissingComponent { .. }) => Ok(None),
        Err(unread) => Err(unread.into()),
    }
}

/// `messages`, as a read gave them, in the order a list of them comes in: the one written first first,
/// and two of one millisecond by their ids, since a read promises no order. One whose time cannot be
/// read comes first.
pub fn oldest_first(mut messages: Vec<(PlacementView, MessageParts)>) -> Vec<(PlacementView, MessageParts)> {
    messages.sort_by_cached_key(|(placement, (_, written, _))| (written_at(written).unwrap_or(0), placement.id()));
    messages
}

/// Who wrote the message `id`, wherever in the node it is; none when the node holds no such message.
pub(crate) async fn author_of(graph: &ProjectGraph, id: EntityId) -> Result<Option<EntityId>> {
    // The routing says that the record is a message: an intention has a placement and a maker too.
    type Written = (PlacementView, (CreatedView, MessageRoutingView));
    Ok(match graph.follow::<Written>(id).await? {
        Followed::Held { found: (_, (written, _)), .. } => Some(written.by()?.id()?),
        Followed::NotHeld => None,
    })
}

/// Replaces the text of the message `message` places, one of `graph`'s project, with `text`, as `by`,
/// in one transaction with who edited it and when and with the `mention` relations that `named`, what
/// the new text's references name, asks for; and then brings those relations to the text the message
/// has, where another edit was made at the same moment ([`settle_mentions`]).
pub(crate) async fn edit(
    graph: &ProjectGraph,
    message: &PlacementView,
    by: EntityId,
    text: &str,
    named: &[EntityId],
) -> Result<()> {
    let before = graph.relations_from(message.id(), Some(RelationKind::Mention)).await?;
    let at = crate::now_ms();
    let trx = graph.begin();
    trx.edit_part::<Message>(message).await?.content()?.replace(text)?;
    lifecycle::record_edit(graph, &trx, message, by, at).await?;
    write_mentions(&trx, by, message.id(), named, WrittenBy::Edit { before }, at).await?;
    trx.commit().await?;
    settle_mentions(graph, message.id(), by, text, named)
        .await
        .context("the message has its new text, but whether its mentions match the text could not be checked")
}

/// Brings the `mention` relations of the message `id` to the text it has, once `by` has given it `text`,
/// which names `named`. Two edits made at once each write the relations their own text asks for, by those
/// they found, while the text comes to be the later one, or to hold the words of both. Each looks again
/// after it has written, so the one that writes last sees all that was written, and looks until it finds
/// nothing to change.
async fn settle_mentions(
    graph: &ProjectGraph,
    id: EntityId,
    by: EntityId,
    text: &str,
    named: &[EntityId],
) -> Result<()> {
    loop {
        let (_, message): (PlacementView, MessageView) = graph.get(id).await?;
        let stored = ops::text(message.content())?;
        let named = if stored == text {
            named.to_vec()
        } else {
            let present = ops::with_present_ids(graph, &stored).await?;
            references::stored(&present).into_iter().map(|(_, id)| id).collect()
        };
        let before = graph.relations_from(id, Some(RelationKind::Mention)).await?;
        let trx = graph.begin();
        if !write_mentions(&trx, by, id, &named, WrittenBy::Edit { before }, crate::now_ms()).await? {
            return Ok(());
        }
        trx.commit().await?;
    }
}

/// Moves the message `message` places, one of `graph`'s project, to `status` in `trx`, and says so in the
/// Commons' words beside it: resolved, by `by` at `at`, or open again, as one made active is. Readers go
/// by the status.
pub(crate) async fn set_status(
    graph: &ProjectGraph,
    trx: &ProjectTransaction,
    message: &PlacementView,
    status: MessageStatus,
    by: EntityId,
    at: i64,
) -> Result<()> {
    trx.edit_part::<MessageRouting>(message).await?.status()?.set(&status)?;
    match status {
        MessageStatus::Active => lifecycle::record_reopening(graph, trx, message).await?,
        MessageStatus::Resolved | MessageStatus::Deleted => {
            let closed = lifecycle::closed(by, at, status.to_string(), None);
            lifecycle::record_ending(graph, trx, message, closed).await?;
        }
    }
    Ok(())
}

/// Gives the message `message` places, one of the transaction's project, the priority `priority` in
/// `trx`. It is no edit of the message's text, so it leaves no `Edited`.
pub(crate) async fn set_priority(
    trx: &ProjectTransaction,
    message: &PlacementView,
    priority: MessagePriority,
) -> Result<()> {
    Ok(trx.edit_part::<MessageRouting>(message).await?.priority()?.set(&priority)?)
}
