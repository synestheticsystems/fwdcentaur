//! A stored record, read as a line of an answer prints it.
//!
//! An answer holds the ids of its records and none of their texts, and a record is printed as it stands when
//! it is printed. So each is followed by its id, in whichever project of the node it is, and what is read
//! first says its kind.
//!
//! Where a value of the record itself does not read, the record cannot be printed. Where it is a value of another
//! that the line only names, a scope it holds in or a record its text refers to, that one is named by its reference
//! alone.
//!
//! A task, a decision or a scope that carries no `Title`, and a message that lacks one of the components
//! every message carries, is not found that way. No operation of fwd's makes one. The search index holds such
//! a record by the words it has, so a search can bring it forward: it then has no line, and the answer's last
//! line counts it.

use crate::search_records::not_read::{value_of, NotRead};
use crate::search_records::to_index::record::{id_named, points_of};
use ankurah::EntityId;
use ankurah_commons::records::ClosedView;
use fwd_core::messages::{self, MessageParts};
use fwd_core::model::{DecisionView, MessageStatus, PlacementView};
use fwd_core::ops::{self, MessageContext};
use fwd_core::project_graph::{text, Followed, ProjectGraph, ProjectGraphError, Referent, Whose};
use fwd_core::{decision_log, intentions};
use fwd_search::search::lines::{PrintedRecord, PrintedScope, ReadScope, Said};
use fwd_search::SearchedKind;
use std::collections::HashSet;

/// The record `id` for a reader of `graph`'s project, whichever project it is in. None for an id that names
/// nothing the node holds, for a message that was deleted, and for a record of a kind that is not searched.
///
/// Its state is the word fwd prints for its status. Each reference in its texts is written out by the name of
/// the record it names now, as fwd shows a text to a reader of that project.
pub(crate) async fn printed_record(graph: &ProjectGraph, id: EntityId) -> Result<Option<PrintedRecord>, NotRead> {
    let Followed::Held { record, project, found } = followed(id, graph.follow_any(id).await)? else {
        return Ok(None);
    };
    let project = project_of(graph, project);
    let (kind, number, title, state, scopes) = match found {
        Referent::Task { title, status } => {
            (SearchedKind::Task, None, title, status.to_string(), worked_in(graph, record).await?)
        }
        Referent::Decision { number, title, status } => {
            let governs = governed_by(graph, record).await?;
            (SearchedKind::Decision, Some(number), title, status.to_string(), governs.into_iter().collect())
        }
        Referent::Scope { title, status } => (SearchedKind::Scope, None, title, status.to_string(), Vec::new()),
        Referent::Intention(title) => {
            let closed = graph.component_of::<ClosedView>(&title).await;
            let closed = closed.map_err(|error| NotRead::failed(record, "whether it is closed", error))?;
            let outcome = value_of(record, "how it ended", intentions::outcome(closed.as_ref()))?;
            let title = value_of(record, "the title", title.title())?;
            (SearchedKind::Intention, None, title, intentions::status(outcome).to_owned(), Vec::new())
        }
        Referent::Message { .. } => return printed_message(graph, record, project).await,
        Referent::Memory(_)
        | Referent::Principal { .. }
        | Referent::Anchor { .. }
        | Referent::Relation { .. }
        | Referent::Touch { .. } => return Ok(None),
    };
    Ok(Some(PrintedRecord {
        kind,
        project: project.to_base64(),
        number,
        title: written_out(graph, record, "the title", &title).await?,
        state,
        scopes: Some(printed_scopes(graph, scopes).await?),
        said: None,
    }))
}

/// The project that following a record from `graph`'s project found it in, by its id.
fn project_of(graph: &ProjectGraph, whose: Whose) -> EntityId {
    match whose {
        Whose::This => graph.record(),
        Whose::Other(other) => other.record,
    }
}

/// The message `id` of `project`, and none once it was deleted.
async fn printed_message(
    graph: &ProjectGraph,
    id: EntityId,
    project: EntityId,
) -> Result<Option<PrintedRecord>, NotRead> {
    let message = graph.follow::<(PlacementView, MessageParts)>(id).await;
    let Followed::Held { found: message, .. } = followed(id, message)? else { return Ok(None) };
    let (_, (says, created, routing)) = &message;
    let status = value_of(id, "the status", routing.status())?;
    if status == MessageStatus::Deleted {
        return Ok(None);
    }
    let asks = points_of(&message)?.asks_someone();
    let content = value_of(id, "the text", text(says.content()))?;
    let scopes = match scopes_of_message(graph, &message).await {
        Ok(scopes) => Some(printed_scopes(graph, scopes).await?),
        // What it is on does not read, which is not the message's own value.
        Err(NotRead::Value { record, .. }) if record != id => None,
        Err(failed) => return Err(failed),
    };
    let written_at = value_of(id, "when it was written", messages::written_at(created))?;
    Ok(Some(PrintedRecord {
        kind: if asks { SearchedKind::Question } else { SearchedKind::Comment },
        project: project.to_base64(),
        number: None,
        title: String::new(),
        state: status.to_string(),
        scopes,
        said: Some(Said {
            day: decision_log::date(written_at),
            text: written_out(graph, id, "the text", &content).await?,
        }),
    }))
}

/// The scopes `message` holds in: those of what it is on, then the one it names. It is on its task, else on
/// its decision, else, for a reply, on the message that opens its thread, as the search index has it
/// (`fwd-search`, `keeping/search_index/ties/from_record.rs`), to which a test holds it. That message is read for
/// what it says of itself, and no thread is followed from it.
async fn scopes_of_message(
    graph: &ProjectGraph,
    message: &(PlacementView, MessageParts),
) -> Result<Vec<EntityId>, NotRead> {
    let points = points_of(message)?;
    let mut scopes = Vec::new();
    if points.task_id.is_none() && points.decision_id.is_none() {
        let (placement, (says, ..)) = message;
        if let Some(opening) = value_of(placement.id(), "the thread", says.thread().and_then(id_named))? {
            let read = graph.follow::<(PlacementView, MessageParts)>(opening).await;
            if let Followed::Held { found: opening, .. } = followed(opening, read)? {
                scopes = scopes_pointed_at(graph, &points_of(&opening)?).await?;
            }
        }
    }
    scopes.extend(scopes_pointed_at(graph, &points).await?);
    Ok(scopes)
}

/// The scopes that a message which points at `points` has from these alone: those of its task, else that of its
/// decision, and the one it names.
async fn scopes_pointed_at(graph: &ProjectGraph, points: &MessageContext) -> Result<Vec<EntityId>, NotRead> {
    let mut scopes = match (points.task_id, points.decision_id) {
        (Some(task), _) => worked_in(graph, task).await?,
        (None, Some(decision)) => governed_by(graph, decision).await?.into_iter().collect(),
        (None, None) => Vec::new(),
    };
    scopes.extend(points.scope_id);
    Ok(scopes)
}

/// The scopes `task` is worked in. A relation by which it is, and that does not read, is passed over, as it is
/// wherever fwd names the scopes of a task.
async fn worked_in(graph: &ProjectGraph, task: EntityId) -> Result<Vec<EntityId>, NotRead> {
    let scopes = ops::worked_in(graph, task).await;
    scopes.map_err(|error| NotRead::failed(task, "the scopes it is worked in", error))
}

/// The scope whose work `decision` governs, and none for one that governs the whole project.
async fn governed_by(graph: &ProjectGraph, decision: EntityId) -> Result<Option<EntityId>, NotRead> {
    match followed(decision, graph.follow::<DecisionView>(decision).await)? {
        Followed::Held { record, found, .. } => {
            value_of(record, "the scope it governs", found.scope().and_then(id_named))
        }
        Followed::NotHeld => Ok(None),
    }
}

/// `scopes` in their order, each once, by its id as it is now, its project and its title. One that the node does not
/// hold is left out, and of one that does not read only its id is given.
async fn printed_scopes(graph: &ProjectGraph, scopes: Vec<EntityId>) -> Result<Vec<PrintedScope>, NotRead> {
    let (mut printed, mut met) = (Vec::with_capacity(scopes.len()), HashSet::new());
    for id in scopes {
        if !met.insert(id) {
            continue;
        }
        let (record, project, title) = match followed(id, graph.follow_any(id).await) {
            Ok(Followed::Held { record, project, found: Referent::Scope { title, .. } }) => (record, project, title),
            Ok(Followed::Held { .. } | Followed::NotHeld) => continue,
            Err(NotRead::Value { .. }) => {
                printed.push(PrintedScope { id: id.to_base64(), read: None });
                continue;
            }
            Err(failed) => return Err(failed),
        };
        // One that was named by an id it had before may have been met by the one it has now.
        if record != id && !met.insert(record) {
            continue;
        }
        let title = written_out(graph, record, "the title", &title).await?;
        let project = project_of(graph, project).to_base64();
        printed.push(PrintedScope { id: record.to_base64(), read: Some(ReadScope { project, title }) });
    }
    Ok(printed)
}

/// `stored`, a text of `record`, with each reference in it written out, as fwd shows a text, but for one to a record
/// that does not read ([`ops::render_references_or_ids`]).
async fn written_out(
    graph: &ProjectGraph,
    record: EntityId,
    part: &'static str,
    stored: &str,
) -> Result<String, NotRead> {
    let written = ops::render_references_or_ids(graph, stored).await;
    written.map_err(|error| NotRead::failed(record, part, error))
}

/// What following `id` gave. To follow a record reads its values too, so an error may be of one of them and not
/// of the read.
fn followed<T>(id: EntityId, read: Result<Followed<T>, ProjectGraphError>) -> Result<Followed<T>, NotRead> {
    const PART: &str = "its project, its status or what names it";
    read.map_err(|error| match error.unread_value() {
        Some(fault) => NotRead::of_a_value(id, PART, fault),
        None => NotRead::failed(id, PART, error),
    })
}

#[cfg(test)]
mod tests;
