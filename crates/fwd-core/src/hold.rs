//! A task on hold: what makes a hold valid, how it is written and ended, and the reason a reader is
//! given of it. Every way into a hold goes through [`hold`], and every way that only ends one
//! through [`release`], the general move of a task's status (`ops::transition`) among them, so that no
//! task is put on hold without its reason and no reason is written for a task that is not.
//!
//! The reason is a comment on the task, by whoever put it on hold, whose `context.move` names the
//! move ([`HELD`]). So it says whose it is and when it was given, names what it names, reaches whom
//! a comment on the task reaches, and is edited where it stands. [`reason`] picks it out of a task's
//! comments; how those are got is each reader's own: natively [`reason_of`] reads them, or
//! [`message_counts_and_hold_reasons`] for many tasks together, and the page finds them among the
//! messages of its standing query ([`reason_on`]).

use crate::messages::{self, MessageParts};
use crate::model::*;
use crate::ops::{self, MOVE_KEY};
use crate::project_graph::{text, ProjectGraph, ProjectGraphError};
use crate::rules::{self, Verb};
use ankurah::property::{PropertyAccessError, PropertyError};
use ankurah::EntityId;
use ankurah_commons::messaging::MessageView;
use anyhow::Result;
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};

/// The move a hold's comment names in its `context.move` ([`MOVE_KEY`]), by which its text is read as
/// the reason of the hold.
pub const HELD: &str = "held";

/// Puts `task` on hold for `reason`, as `by`, or gives a task on hold another reason: it is on hold until
/// it is released, started or otherwise moved, and keeps nothing of the status it had (D293, "Hold is a
/// status of a task and means stop working on it. Task has no hold field, and why a task is held is said
/// in a comment"). The reason is kept as a comment on the task, written with the status in one
/// transaction: its text is the reason and nothing else, trimmed, each reference in it stored as a post
/// stores one, so a reader is given it whole. It is dated after the comment of every earlier hold of the
/// task ([`dated_last`]), so that its reason is the one a reader is given. Routing tells of it whom a
/// comment on the task tells, those the reason names among them, and never `by`. Refused, with nothing
/// written, for a task that no hold parks, saying what its status is, and for a blank reason
/// (`rules::can_hold`); and for a reason that names something that is not there, in the words a post is
/// refused in. A task that someone finishes, or moves to another project, while the reason is read is
/// refused too, and stays as they left it.
pub async fn hold(graph: &ProjectGraph, by: EntityId, task: EntityId, reason: &str) -> Result<TaskStatus> {
    // Before the reason is read, since reading one that names a file makes a highlight.
    rules::can_hold(graph.get::<TaskView>(task).await?.status()?, reason)?;
    let said = ops::read_move_reason(graph, by, reason).await?;
    let at = dated_last(graph, task).await?;
    // Read again: what the reason names is asked for one after another, and what someone made of the task
    // meanwhile would be written over.
    let view: TaskView = graph.get(task).await?;
    let status = view.status()?;
    rules::can_hold(status, reason)?;
    let on_hold = rules::transition(status, Verb::Hold, view.needs_review()?)?;
    let trx = graph.begin();
    let m = trx.edit(&view)?;
    m.status()?.set(&on_hold)?;
    m.updated()?.set(&crate::now_ms())?;
    ops::transition_comment(&trx, by, task, HELD, said.text, &said.named, at).await?;
    trx.commit().await?;
    Ok(on_hold)
}

/// The time a comment of a hold of `task` made now is given: now, or a millisecond after the latest of its
/// earlier holds' where that one is dated no earlier, as one written before the clock was set back can be.
/// The latest by its time gives the reason ([`reason`]), so the new one is dated after it whatever the clock
/// says. A comment that does not read is passed over, since no comment keeps a task from being put on hold.
async fn dated_last(graph: &ProjectGraph, task: EntityId) -> Result<i64> {
    let comments: Vec<(PlacementView, MessageParts)> = graph.messages_about("task", task).await?;
    let latest = comments.iter().filter_map(|comment| held_at(comment).ok().flatten()).max();
    let now = crate::now_ms();
    Ok(latest.map_or(now, |(at, _)| now.max(at.saturating_add(1))))
}

/// Returns `task` from on hold to open, whatever it was before the hold, with the assignee it has. A task
/// that is not on hold has nothing to release: it stays as it is, nothing is written, and its status is
/// given back. A release writes no comment and tells no one; the comments of the task's holds stay, and
/// give no reason once it is not on hold ([`reason_of`]).
pub async fn release(graph: &ProjectGraph, task: EntityId) -> Result<TaskStatus> {
    let view: TaskView = graph.get(task).await?;
    let status = view.status()?;
    if status != TaskStatus::OnHold {
        return Ok(status);
    }
    let released = rules::transition(status, Verb::Release, view.needs_review()?)?;
    let trx = graph.begin();
    let m = trx.edit(&view)?;
    m.status()?.set(&released)?;
    m.updated()?.set(&crate::now_ms())?;
    trx.commit().await?;
    Ok(released)
}

/// The reason a task on hold is on hold for, as `comments`, the comments on it in any order, give it:
/// the text of the latest that records a hold ([`HELD`]), by when it was written and then by its id,
/// whole, each reference in it as it is stored. None where no comment records a hold, and where the
/// latest is blank, which is no reason and in whose place no earlier hold's is given. An error where
/// one of them does not read, so that no reader takes a reason it could not read for none.
pub fn reason<'a>(
    comments: impl IntoIterator<Item = &'a (PlacementView, MessageParts)>,
) -> Result<Option<String>, PropertyAccessError> {
    let mut latest: Option<((i64, EntityId), &MessageView)> = None;
    for comment in comments {
        let Some(held_at) = held_at(comment)? else { continue };
        if latest.is_none_or(|(latest, _)| latest < held_at) {
            let (_, (said, ..)) = comment;
            latest = Some((held_at, said));
        }
    }
    let Some((_, said)) = latest else { return Ok(None) };
    Ok(Some(text(said.content())?).filter(|reason| !reason.trim().is_empty()))
}

/// The reason `task` is on hold for ([`reason`]), found among `messages`, which may be on anything. An
/// error too where one that records a hold does not say of which task, since it may be the latest hold of
/// this one, and where one says neither its task nor whether it records a hold.
pub fn reason_on<'a>(
    task: EntityId,
    messages: impl IntoIterator<Item = &'a (PlacementView, MessageParts)>,
) -> Result<Option<String>, PropertyAccessError> {
    let mut on_it = Vec::new();
    for message in messages {
        let (_, (_, _, routing)) = message;
        match task_of(routing) {
            Ok(about) if about == Some(task) => on_it.push(message),
            Err(unread) if records_a_hold(routing).unwrap_or(true) => return Err(unread),
            Ok(_) | Err(_) => {}
        }
    }
    reason(on_it)
}

/// The task a message is on, by its `routing`; none for one on no task.
fn task_of(routing: &MessageRoutingView) -> Result<Option<EntityId>, PropertyAccessError> {
    Ok(routing.task()?.map(|task| task.id().map_err(PropertyError::from)).transpose()?)
}

/// Whether a message records a hold ([`HELD`]), by its `routing`.
fn records_a_hold(routing: &MessageRoutingView) -> Result<bool, PropertyAccessError> {
    let context: Value = routing.context()?.into();
    Ok(context.get(MOVE_KEY).and_then(Value::as_str) == Some(HELD))
}

/// When `comment` was written, and its id, which say between them which of a task's holds is the latest; none
/// for a comment that records no hold ([`HELD`]).
fn held_at(
    (placement, (_, created, routing)): &(PlacementView, MessageParts),
) -> Result<Option<(i64, EntityId)>, PropertyAccessError> {
    if !records_a_hold(routing)? {
        return Ok(None);
    }
    Ok(Some((messages::written_at(created)?, placement.id())))
}

/// The reason `task` is on hold for ([`reason`]), read from the comments on it wherever they were
/// written; none, with nothing read, for a task that is not on hold, whatever comments its earlier
/// holds left. A comment that does not read is [`ProjectGraphError::Property`], apart from a read that
/// failed.
pub async fn reason_of(graph: &ProjectGraph, task: &TaskView) -> Result<Option<String>, ProjectGraphError> {
    if task.status()? != TaskStatus::OnHold {
        return Ok(None);
    }
    Ok(reason(&graph.messages_about("task", task.id()).await?)?)
}

/// What the messages about a task say of it where many tasks are given together
/// ([`message_counts_and_hold_reasons`]): how many there are, and why it is on hold.
pub struct MessageCountAndHoldReason {
    pub message_count: usize,
    /// The reason the task is on hold for ([`reason`]); none for a task that is not on hold.
    pub hold_reason: Result<Option<String>, PropertyAccessError>,
}

/// How many messages each of `tasks` has and the reason each on hold is on hold for, by the task; a task
/// with no message is not there. The messages about a task on hold are read once, whole, and both are taken
/// from them, so that a count holds the comment whose reason stands beside it whatever is written
/// meanwhile; those about any other task are only counted, and read by what they are about alone.
pub async fn message_counts_and_hold_reasons(
    graph: &ProjectGraph,
    tasks: impl IntoIterator<Item = &TaskView>,
) -> Result<HashMap<EntityId, MessageCountAndHoldReason>, ProjectGraphError> {
    let (mut on_hold, mut others) = (BTreeSet::new(), BTreeSet::new());
    for task in tasks {
        let among = if task.status()? == TaskStatus::OnHold { &mut on_hold } else { &mut others };
        among.insert(task.id());
    }
    let mut comments_on_hold: HashMap<EntityId, Vec<(PlacementView, MessageParts)>> = HashMap::new();
    for comment in graph.messages_about_any::<(PlacementView, MessageParts)>("task", &on_hold).await? {
        let (_, (_, _, routing)) = &comment;
        if let Some(task) = task_of(routing)? {
            comments_on_hold.entry(task).or_default().push(comment);
        }
    }
    let mut about: HashMap<EntityId, MessageCountAndHoldReason> = HashMap::new();
    for (task, comments) in comments_on_hold {
        about.insert(task, MessageCountAndHoldReason { message_count: comments.len(), hold_reason: reason(&comments) });
    }
    for (_, routing) in graph.messages_about_any::<(PlacementView, MessageRoutingView)>("task", &others).await? {
        if let Some(task) = task_of(&routing)? {
            about
                .entry(task)
                .or_insert(MessageCountAndHoldReason { message_count: 0, hold_reason: Ok(None) })
                .message_count += 1;
        }
    }
    Ok(about)
}
