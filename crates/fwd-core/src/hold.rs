//! A task on hold: what makes a hold valid, how it is written and ended, and the reason a reader is
//! given of it. Every way into a hold goes through [`hold`], and every way that only ends one
//! through [`release`], so that no task is put on hold without its reason and no reason is written
//! for a task that is not.
//!
//! The reason is a comment on the task, by whoever put it on hold, whose `context.move` names the
//! move ([`HELD`]). So it says whose it is and when it was given, names what it names, reaches whom
//! a comment on the task reaches, and is edited where it stands. [`reason`] picks it out of a task's
//! comments; how those are got is each reader's own: natively [`reason_of`] reads them, and the page
//! has them from its standing query of messages.

use crate::model::*;
use crate::ops::{self, MOVE_KEY};
use crate::project_graph::{text, ProjectGraph, ProjectGraphError};
use crate::rules::{self, ShownStatus};
use ankurah::property::PropertyAccessError;
use ankurah::EntityId;
use anyhow::Result;
use serde_json::Value;

/// The move a hold's comment names in its `context.move` ([`MOVE_KEY`]), by which its text is read as
/// the reason of the hold.
pub const HELD: &str = "held";

/// Puts `task` on hold for `reason`, as `by`, or gives the hold it has another reason: the task is on
/// hold until it is released or moved (D281, "A task on hold has the status on hold: it is in progress
/// nowhere"). Its stored status stays, so that a release returns it to where it was. The reason is
/// kept as a comment on the task, written with the hold in one transaction: its text is the reason
/// and nothing else, trimmed, each reference in it stored as a post stores one, so a reader is given
/// it whole. Routing tells of it whom a comment on the task tells, those the reason names among them,
/// and never `by`. Refused, with nothing written, unless the task is open or in progress, saying what
/// its status is; for a blank reason (`rules::can_hold`); and for one that names something that is
/// not there, in the words a post is refused in.
pub async fn hold(graph: &ProjectGraph, by: EntityId, task: EntityId, reason: &str) -> Result<()> {
    let view: TaskView = graph.get(task).await?;
    rules::can_hold(view.status()?, reason)?;
    let said = ops::read_move_reason(graph, by, reason).await?;
    let trx = graph.begin();
    let m = trx.edit(&view)?;
    m.hold()?.set(&Some(reason.to_string()))?;
    m.updated()?.set(&crate::now_ms())?;
    ops::transition_comment(&trx, by, task, HELD, said.text, &said.named).await?;
    trx.commit().await?;
    Ok(())
}

/// Ends the hold of `task` and leaves its stored status, so that the task is again what it was
/// before the hold: one put on hold while in progress is in progress again, with the assignee it
/// has. It ends a hold whatever the task's status, the hold a build from before D281 left on a
/// task that is neither open nor in progress too, and changes nothing on a task that has none. It
/// writes no comment and tells no one; the comments of the task's holds stay, and give no reason
/// once it is not on hold ([`reason_of`]).
pub async fn release(graph: &ProjectGraph, task: EntityId) -> Result<()> {
    let view: TaskView = graph.get(task).await?;
    if view.hold()?.is_none() {
        return Ok(());
    }
    let trx = graph.begin();
    let m = trx.edit(&view)?;
    m.hold()?.set(&None)?;
    m.updated()?.set(&crate::now_ms())?;
    trx.commit().await?;
    Ok(())
}

/// The reason a task on hold is on hold for, as `comments`, the comments on it in any order, give it:
/// the text of the latest that records a hold ([`HELD`]), by when it was written and then by its id,
/// whole, each reference in it as it is stored. None where no comment records a hold, and where the
/// latest is blank, which is no reason and in whose place no earlier hold's is given. An error where
/// one of them does not read, so that no reader takes a reason it could not read for none.
pub fn reason<'a>(comments: impl IntoIterator<Item = &'a MessageView>) -> Result<Option<String>, PropertyAccessError> {
    let mut latest: Option<((i64, EntityId), &MessageView)> = None;
    for comment in comments {
        let context: Value = comment.context()?.into();
        if context.get(MOVE_KEY).and_then(Value::as_str) != Some(HELD) {
            continue;
        }
        let written = (comment.created()?, comment.id());
        if latest.is_none_or(|(latest, _)| latest < written) {
            latest = Some((written, comment));
        }
    }
    let Some((_, comment)) = latest else { return Ok(None) };
    Ok(Some(text(comment.content())?).filter(|reason| !reason.trim().is_empty()))
}

/// The reason `task` is on hold for ([`reason`]), read from the comments on it wherever they were
/// written; none, with nothing read, for a task that is not on hold, whatever comments its earlier
/// holds left. A comment that does not read is [`ProjectGraphError::Property`], apart from a read that
/// failed.
pub async fn reason_of(graph: &ProjectGraph, task: &TaskView) -> Result<Option<String>, ProjectGraphError> {
    if rules::shown_status(task.status()?, task.hold()?.as_deref()) != ShownStatus::OnHold {
        return Ok(None);
    }
    Ok(reason(&graph.messages_about("task", task.id()).await?)?)
}
