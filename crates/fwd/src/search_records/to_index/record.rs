//! A stored record of each kind that is searched, read into what the search index is handed.
//!
//! Each kind has a function of its own, which takes the view of the component that makes a record one of that
//! kind. So a memory, which carries a placement and a title as an intention does, can be handed to none.
//!
//! The version of a record says that the record changed, and not that this mapping did. A build that hands in
//! something else for the same record therefore raises the layout of the search index too (`LAYOUT` in
//! `fwd-search`, `keeping/search_index/file/layout.rs`), or the rows an older build wrote would stand.

use super::at_version::AtVersion;
use crate::search_records::not_read::{value_of, NotRead};
use ankurah::component::Component;
use ankurah::property::{PropertyAccessError, PropertyError};
use ankurah::{EntityId, Ref, View};
use ankurah_commons::cognition::IntentionView;
use ankurah_commons::records::{AcceptanceCriteriaView, DescriptionView, LabelsView, ReasonView, TitleView};
use fwd_core::messages::MessageParts;
use fwd_core::model::{DecisionView, MessageStatus, PlacementView, ScopeView, TaskView};
use fwd_core::ops::{self, MessageContext};
use fwd_core::project_graph::{text, InProjectView, ProjectGraph};
use fwd_search::keeping::search_index::handed_in::record::{RecordFields, VersionedRecord};
use std::ops::Deref;

/// A record as it was read from the store, at the version it had there. Its texts are as they are stored: a
/// reference in one stays `[[<id>]]`, by which the search finds the record that names an id.
#[derive(Debug)]
pub(crate) struct StoredRecord {
    id: String,
    /// The project the record itself names.
    project: String,
    version: Vec<u8>,
    fields: StoredFields,
}

/// What [`RecordFields`] borrows.
#[derive(Debug)]
enum StoredFields {
    Task {
        title: String,
        what: String,
        why: String,
        done_when: String,
        labels: Vec<String>,
    },
    Decision {
        number: i64,
        title: String,
        decision: String,
        context: String,
        consequences: String,
        scope: Option<String>,
    },
    Message {
        asks: bool,
        text: String,
        task: Option<String>,
        decision: Option<String>,
        scope: Option<String>,
        thread: Option<String>,
        deleted: bool,
    },
    Intention {
        title: String,
        description: String,
    },
    Scope {
        title: String,
        purpose: String,
    },
}

/// A graph is given to read the record's other components through, and may be that of any project of the node:
/// the record names its own project.
impl StoredRecord {
    pub(crate) async fn task(graph: &ProjectGraph, task: AtVersion<TaskView>) -> Result<StoredRecord, NotRead> {
        let (task, version) = task.into_parts();
        let fields = StoredFields::Task {
            title: title_of(graph, &task).await?,
            what: description_of(graph, &task).await?,
            why: carried(graph, &task, "the reason", |why: ReasonView| text(why.reason())).await?,
            done_when: carried(graph, &task, "the acceptance criteria", |done_when: AcceptanceCriteriaView| {
                text(done_when.criteria())
            })
            .await?,
            labels: carried(graph, &task, "the labels", |labels: LabelsView| ops::labels_of(&labels)).await?,
        };
        StoredRecord::of(&task, version, fields)
    }

    pub(crate) async fn decision(
        graph: &ProjectGraph,
        decision: AtVersion<DecisionView>,
    ) -> Result<StoredRecord, NotRead> {
        let (view, version) = decision.into_parts();
        let id = view.id();
        let fields = StoredFields::Decision {
            number: value_of(id, "the number", view.number())?,
            title: title_of(graph, &view).await?,
            decision: value_of(id, "the ruling", text(view.decision()))?,
            context: value_of(id, "the context", text(view.context()))?,
            consequences: value_of(id, "the consequences", text(view.consequences()))?,
            scope: value_of(id, "the scope it governs", view.scope().and_then(id_named))?
                .map(|scope| scope.to_base64()),
        };
        StoredRecord::of(&view, version, fields)
    }

    pub(crate) async fn scope(graph: &ProjectGraph, scope: AtVersion<ScopeView>) -> Result<StoredRecord, NotRead> {
        let (scope, version) = scope.into_parts();
        let fields = StoredFields::Scope {
            title: title_of(graph, &scope).await?,
            purpose: value_of(scope.id(), "what it is for", text(scope.intention()))?,
        };
        StoredRecord::of(&scope, version, fields)
    }

    /// A question or a comment. A deleted one is read too, and says that it was deleted.
    pub(crate) fn message(message: AtVersion<(PlacementView, MessageParts)>) -> Result<StoredRecord, NotRead> {
        let (view, version) = message.into_parts();
        let points = points_of(&view)?;
        let (placement, (said, _, routing)) = &view;
        let id = placement.id();
        let fields = StoredFields::Message {
            asks: points.asks_someone(),
            text: value_of(id, "the text", text(said.content()))?,
            task: points.task_id.map(|task| task.to_base64()),
            decision: points.decision_id.map(|decision| decision.to_base64()),
            scope: points.scope_id.map(|scope| scope.to_base64()),
            thread: value_of(id, "the thread", said.thread().and_then(id_named))?.map(|thread| thread.to_base64()),
            deleted: value_of(id, "the status", routing.status())? == MessageStatus::Deleted,
        };
        StoredRecord::of(placement, version, fields)
    }

    pub(crate) async fn intention(
        graph: &ProjectGraph,
        intention: AtVersion<(PlacementView, IntentionView)>,
    ) -> Result<StoredRecord, NotRead> {
        let ((placement, _), version) = intention.into_parts();
        let fields = StoredFields::Intention {
            title: title_of(graph, &placement).await?,
            description: description_of(graph, &placement).await?,
        };
        StoredRecord::of(&placement, version, fields)
    }

    /// The record `own` names the project of.
    fn of(own: &impl InProjectView, version: Vec<u8>, fields: StoredFields) -> Result<StoredRecord, NotRead> {
        let project = value_of(own.id(), "the project", own.project_id())?;
        Ok(StoredRecord { id: own.id().to_base64(), project: project.to_base64(), version, fields })
    }

    /// The record as the search index is handed it.
    pub(crate) fn versioned(&self) -> VersionedRecord<'_> {
        let fields = match &self.fields {
            StoredFields::Task { title, what, why, done_when, labels } => {
                RecordFields::Task { title, what, why, done_when, labels }
            }
            StoredFields::Decision { number, title, decision, context, consequences, scope } => {
                RecordFields::Decision {
                    number: *number,
                    title,
                    decision,
                    context,
                    consequences,
                    scope: scope.as_deref(),
                }
            }
            StoredFields::Message { asks, text, task, decision, scope, thread, deleted } => RecordFields::Message {
                asks: *asks,
                text,
                task: task.as_deref(),
                decision: decision.as_deref(),
                scope: scope.as_deref(),
                thread: thread.as_deref(),
                deleted: *deleted,
            },
            StoredFields::Intention { title, description } => RecordFields::Intention { title, description },
            StoredFields::Scope { title, purpose } => RecordFields::Scope { title, purpose },
        };
        VersionedRecord { id: &self.id, project: &self.project, version: &self.version, fields }
    }
}

/// What `message` is about, and whether it asks someone, by fwd's one rule for both.
pub(in crate::search_records) fn points_of(message: &(PlacementView, MessageParts)) -> Result<MessageContext, NotRead> {
    value_of(message.0.id(), "what it is about and whom it asks", MessageContext::from_view(message))
}

/// The title of `record`, as it stands: a title whose value is missing does not read, where a collaborative
/// text without one is empty.
async fn title_of(graph: &ProjectGraph, record: &impl View) -> Result<String, NotRead> {
    carried(graph, record, "the title", |title: TitleView| title.title()).await
}

async fn description_of(graph: &ProjectGraph, record: &impl View) -> Result<String, NotRead> {
    carried(graph, record, "the description", |description: DescriptionView| text(description.description())).await
}

/// What `read` gives of the component `C` that `record` carries, and an empty value where it carries none: a
/// read that named the component beside the record's own would not find such a record, and would say nothing.
async fn carried<C, T: Default>(
    graph: &ProjectGraph,
    record: &impl View,
    part: &'static str,
    read: impl FnOnce(C) -> Result<T, PropertyAccessError>,
) -> Result<T, NotRead>
where
    C: View<Model: Component<View = C>>,
{
    let component = graph.component_of::<C>(record).await.map_err(|e| NotRead::failed(record.id(), part, e))?;
    component.map_or_else(|| Ok(T::default()), |component| value_of(record.id(), part, read(component)))
}

/// The id that a field which may name a record holds.
pub(in crate::search_records) fn id_named<M>(
    named: Option<impl Deref<Target = Ref<M>>>,
) -> Result<Option<EntityId>, PropertyAccessError> {
    Ok(named.map(|named| named.id()).transpose().map_err(PropertyError::from)?)
}

#[cfg(test)]
mod tests;
