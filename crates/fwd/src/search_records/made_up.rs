//! What the tests of these readings, and of what reads through them, share: two projects over one store, the
//! records several of them make, those that no operation of fwd's makes among them, and a search index in a
//! folder of its own.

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
use ankurah::EntityId;
use ankurah_commons::cognition::IntentionView;
use ankurah_commons::records::Title;
use anyhow::Result;
use fwd_core::memories::{self, Actor, NewMemory, PlacedMemory};
use fwd_core::messages::MessageParts;
use fwd_core::model::{
    AgentRole, DecisionView, MessageRouting, MessageStatus, PlacementView, RelationView, ScopeView, TaskView,
};
use fwd_core::ops::{self, CreateTask};
use fwd_core::project_graph::{ProjectGraph, RecordViews};
use fwd_core::working_set::Holder;
use fwd_search::keeping::search_index::handed_in::sweep::{Swept, DRIFT_ALLOWED};
use fwd_search::SearchIndex;
use rusqlite::{Connection, OpenFlags};
use std::collections::HashSet;
use std::convert::Infallible;
use std::path::PathBuf;
use two::Two;

/// The agent of a session of its own that writes a memory down.
const AGENT: &str = "claude-code:s1/main";

/// A task of alpha's that is titled `title` and has nothing else to say.
pub(crate) async fn task(w: &Two, title: &str) -> Result<EntityId> {
    ops::create_task(&w.alpha, w.ines, CreateTask { title: title.into(), ..Default::default() }).await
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

    /// The rows `sql` selects of the file, each column of them a text.
    pub(super) fn rows(&self, sql: &str) -> Result<Vec<Vec<String>>> {
        let conn = Connection::open_with_flags(&self.file, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let mut select = conn.prepare(sql)?;
        let columns = select.column_count();
        let rows = select.query_map([], |row| (0..columns).map(|column| row.get(column)).collect())?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}
