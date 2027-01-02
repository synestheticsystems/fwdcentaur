//! What the tests of these readings, and of what reads through them, share: two projects over one store, the
//! records several of them make, those that no operation of fwd's makes among them, and a search index in a
//! folder of its own.

#[path = "../../../fwd-core/tests/common/message.rs"]
mod message;
#[path = "../../../fwd-core/tests/common/relation_of_a_word.rs"]
pub(crate) mod relation_of_a_word;
#[path = "../../../fwd-core/tests/common/two.rs"]
pub(crate) mod two;
#[path = "../../../fwd-core/tests/common/unreadable_message.rs"]
pub(super) mod unreadable_message;
#[path = "../../../fwd-core/tests/common/untitled.rs"]
pub(super) mod untitled;

use super::to_index::at_version::AtVersion;
use super::to_index::record::StoredRecord;
use super::to_index::relation::StoredRelation;
use ankurah::{EntityId, Ref, View};
use ankurah_commons::cognition::IntentionView;
use ankurah_commons::messaging::Message;
use ankurah_commons::records::Title;
use anyhow::Result;
use fwd_core::decision_log;
use fwd_core::memories::{self, Actor, NewMemory, PlacedMemory};
use fwd_core::messages::MessageParts;
use fwd_core::model::{
    AgentRole, DecisionView, MessageRouting, MessageStatus, PlacementView, RelationView, Scope, ScopeView, Task,
    TaskView,
};
use fwd_core::ops::{self, CreateScope, CreateTask, MessageContext};
use fwd_core::project_graph::{ProjectGraph, RecordViews};
use fwd_core::working_set::Holder;
use fwd_search::keeping::search_index::handed_in::sweep::{Swept, DRIFT_ALLOWED};
use fwd_search::SearchIndex;
use rusqlite::{Connection, OpenFlags};
use std::collections::HashSet;
use std::convert::Infallible;
use std::path::PathBuf;
use std::time::Duration;
use two::Two;

/// The day [`comment_by_hand`] has a comment written on.
pub(super) const WRITTEN_ON: &str = "2026-03-05";

/// The agent of a session of its own that writes a memory down.
const AGENT: &str = "claude-code:s1/main";

/// A task of alpha's that is titled `title` and has nothing else to say.
pub(crate) async fn task(w: &Two, title: &str) -> Result<EntityId> {
    ops::create_task(&w.alpha, w.ines, CreateTask { title: title.into(), ..Default::default() }).await
}

pub(super) async fn scope(w: &Two, title: &str) -> Result<EntityId> {
    ops::create_scope(&w.alpha, w.ines, CreateScope { title: title.into(), ..Default::default() }).await
}

/// A task of alpha's whose title holds no value.
pub(super) async fn untitled_task(w: &Two) -> Result<EntityId> {
    let own: Task = w.alpha.get::<TaskView>(task(w, "Count the lanterns").await?).await?.to_model()?;
    let trx = w.node.begin();
    let id = trx.create(&(own, untitled::Title {})).await?.0.id();
    trx.commit().await?;
    Ok(id)
}

/// A scope of alpha's whose title holds no value.
pub(super) async fn untitled_scope(w: &Two) -> Result<EntityId> {
    // One that says nothing of what it is for holds no value there, and is not read back whole.
    let whole = CreateScope { title: "The quay".into(), intention: "No boat waits".into(), ..Default::default() };
    let whole = ops::create_scope(&w.alpha, w.ines, whole).await?;
    let own: Scope = w.alpha.get::<ScopeView>(whole).await?.to_model()?;
    let trx = w.node.begin();
    let id = trx.create(&(own, untitled::Title {})).await?.0.id();
    trx.commit().await?;
    Ok(id)
}

/// A comment of Ines's in alpha that names `thread` as the message that opens its thread, and `scope`, and
/// nothing else: on one that is posted, fwd writes what its thread is about too, and an id it had before is
/// written as the one it has now.
pub(super) async fn comment_by_hand(
    w: &Two,
    text: &str,
    thread: Option<EntityId>,
    scope: Option<EntityId>,
) -> Result<EntityId> {
    comment_about_by_hand(w, text, thread, MessageContext { scope_id: scope, ..Default::default() }).await
}

/// [`comment_by_hand`], which names the task, the decision and the scope of `about`, as many as there are.
pub(super) async fn comment_about_by_hand(
    w: &Two,
    text: &str,
    thread: Option<EntityId>,
    about: MessageContext,
) -> Result<EntityId> {
    let at = decision_log::parse_date(WRITTEN_ON)?;
    let (placement, says, created, routing) = message::by_hand(w.alpha.project(), w.ines, at, text);
    let says = Message { thread: thread.map(Ref::new), ..says };
    let routing = MessageRouting {
        task: about.task_id.map(Ref::new),
        decision: about.decision_id.map(Ref::new),
        scope: about.scope_id.map(Ref::new),
        ..routing
    };
    let trx = w.alpha.begin();
    let id = trx.create(&(placement, says, created, routing)).await?.0.id();
    trx.commit().await?;
    Ok(id)
}

/// Sets the title of `task` and nothing else of it: every amendment that fwd makes of a task writes its own
/// component too.
pub(crate) async fn retitle(graph: &ProjectGraph, task: EntityId, title: &str) -> Result<()> {
    let view: TaskView = graph.get(task).await?;
    let trx = graph.begin();
    trx.edit_part::<Title>(&view).await?.title()?.set(&title.to_string())?;
    trx.commit().await?;
    Ok(())
}

/// Gives a message of `graph`'s project `status`. No operation of fwd's deletes one.
pub(crate) async fn set_status(graph: &ProjectGraph, message: EntityId, status: MessageStatus) -> Result<()> {
    let placement: PlacementView = graph.get(message).await?;
    let trx = graph.begin();
    trx.edit_part::<MessageRouting>(&placement).await?.status()?.set(&status)?;
    trx.commit().await?;
    Ok(())
}

/// A memory of `graph`'s project, titled "Lanterns are counted at noon", with the agent that wrote it down.
pub(crate) async fn remembered(graph: &ProjectGraph) -> Result<(Actor, PlacedMemory)> {
    let lead = ops::add_principal(graph, "lead-nora", Some(AgentRole::Lead), None, None, None, Some(AGENT)).await?;
    let nora = Actor::read(graph, lead, Holder::Agent(AGENT)).await?;
    let new =
        NewMemory { title: "Lanterns are counted at noon", why: "A lit one hides its neighbour", description: "" };
    let kept = memories::create(graph, &nora, new).await?.memory;
    Ok((nora, kept))
}

/// The record `id` of `graph`'s project, at the version it has now.
pub(super) async fn as_it_stands<V: RecordViews>(graph: &ProjectGraph, id: EntityId) -> Result<AtVersion<V>> {
    Ok(AtVersion::of(graph.get(id).await?))
}

/// Every record of the project that is searched, each kind by its own view.
async fn every_record(graph: &ProjectGraph) -> Result<Vec<StoredRecord>> {
    let mut records = Vec::new();
    for task in graph.all::<TaskView>().await? {
        records.push(StoredRecord::task(graph, AtVersion::of(task)).await?);
    }
    for decision in graph.all::<DecisionView>().await? {
        records.push(StoredRecord::decision(graph, AtVersion::of(decision)).await?);
    }
    for scope in graph.all::<ScopeView>().await? {
        records.push(StoredRecord::scope(graph, AtVersion::of(scope)).await?);
    }
    for message in graph.all::<(PlacementView, MessageParts)>().await? {
        records.push(StoredRecord::message(AtVersion::of(message))?);
    }
    for intention in graph.all::<(PlacementView, IntentionView)>().await? {
        records.push(StoredRecord::intention(graph, AtVersion::of(intention)).await?);
    }
    Ok(records)
}

/// Every relation of the project that is handed in.
async fn every_relation(graph: &ProjectGraph) -> Result<Vec<StoredRelation>> {
    let relations = graph.all::<RelationView>().await?;
    let ids: HashSet<EntityId> = relations.iter().map(RelationView::id).collect();
    let held = |id: EntityId| Ok::<_, Infallible>(ids.contains(&id));
    let read = relations.into_iter().map(|relation| StoredRelation::read(AtVersion::of(relation), held));
    Ok(read.filter_map(Result::transpose).collect::<Result<_, _>>()?)
}

/// Fills `index` whole from the projects of `graphs`, through a sweep, as whoever keeps the search index does it.
pub(crate) async fn fill(index: &mut SearchIndex, graphs: &[&ProjectGraph]) -> Result<()> {
    let mut sweep = index.sweep(DRIFT_ALLOWED)?;
    for graph in graphs {
        for record in every_record(graph).await? {
            sweep.hand_in(&record.versioned())?;
        }
        for relation in every_relation(graph).await? {
            sweep.hand_in_relation(&relation.versioned())?;
        }
    }
    assert_eq!(sweep.end()?, Swept { records: 0, relations: 0 });
    Ok(())
}

/// A search index in a folder that goes when the test ends.
pub(crate) struct ScratchIndex {
    pub(crate) index: SearchIndex,
    file: PathBuf,
    _folder: tempfile::TempDir,
}

impl ScratchIndex {
    pub(super) fn new() -> Result<ScratchIndex> {
        let folder = tempfile::tempdir()?;
        let file = folder.path().join("search.sqlite");
        Ok(ScratchIndex { index: SearchIndex::open(&file)?, file, _folder: folder })
    }

    /// One filled whole from the projects of `graphs`.
    pub(crate) async fn filled_from(graphs: &[&ProjectGraph]) -> Result<ScratchIndex> {
        let mut scratch = ScratchIndex::new()?;
        fill(&mut scratch.index, graphs).await?;
        Ok(scratch)
    }

    /// The same search index, opened as a search opens it.
    pub(crate) fn opened_to_search(&self) -> Result<SearchIndex> {
        Ok(SearchIndex::open_read_only(&self.file, Duration::from_secs(1))?)
    }

    /// The rows `sql` selects of the file, each column of them a text.
    pub(super) fn rows(&self, sql: &str) -> Result<Vec<Vec<String>>> {
        let conn = Connection::open_with_flags(&self.file, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let mut select = conn.prepare(sql)?;
        let columns = select.column_count();
        let rows = select.query_map([], |row| (0..columns).map(|column| row.get(column)).collect())?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}
