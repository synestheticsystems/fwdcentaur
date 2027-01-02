//! What an answer prints of its records, read for a crate that prints synchronously from a graph whose every
//! read is `async`.
//!
//! A search and the printing of its answer are plain calls, and a read of the graph has to be waited for. The
//! daemon answers on the workers of its runtime, and tokio refuses, by a panic, to wait there. So whoever
//! searches does it on a blocking thread, which may wait: [`with_reader`] starts one, and is the one way to a
//! [`GraphReader`], so that none is held anywhere else.

use super::printed::printed_record;
use crate::search_records::not_read::NotRead;
use ankurah::EntityId;
use anyhow::{Context, Result};
use fwd_core::project_graph::ProjectGraph;
use fwd_search::search::lines::{PrintedRecord, ReadError, RecordRead, RecordReader};
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use tokio::runtime::Handle;

/// Does `work` on a blocking thread, with a reader of what is printed of the node's records for a searcher in
/// `graph`'s project, and gives what `work` gave. It is for one answer, the search and its printing together.
///
/// `work` owns all that it uses, the open search index among it, since it runs on that thread to its end, also
/// when whoever asked no longer waits. A panic in it is an error here.
pub(crate) async fn with_reader<T: Send + 'static>(
    graph: &ProjectGraph,
    work: impl FnOnce(&GraphReader) -> T + Send + 'static,
) -> Result<T> {
    let (graph, runtime) = (graph.clone(), Handle::current());
    let done = tokio::task::spawn_blocking(move || work(&GraphReader::of(graph, runtime))).await;
    done.context("the thread that was to answer a search ended without an answer")
}

/// Reads what is printed of the records of a node, for a searcher in one project of it.
///
/// An answer asks for a record several times: for its own line, for that of a comment on it, for what a line
/// shares with it. Each is read once, and stands through the answer as it was first read, also as one that is
/// not there or does not read. A read that failed is not kept.
pub(crate) struct GraphReader {
    graph: ProjectGraph,
    runtime: Handle,
    records: RefCell<HashMap<EntityId, RecordRead>>,
    /// The name of each project of the node, read when one is first asked for.
    projects: OnceCell<HashMap<EntityId, String>>,
}

impl GraphReader {
    fn of(graph: ProjectGraph, runtime: Handle) -> GraphReader {
        GraphReader { graph, runtime, records: RefCell::default(), projects: OnceCell::new() }
    }
}

impl RecordReader for GraphReader {
    fn record(&self, record: &str) -> Result<RecordRead, ReadError> {
        let id: EntityId = record.parse()?;
        if let Some(kept) = self.records.borrow().get(&id) {
            return Ok(kept.clone());
        }
        let read = told(self.runtime.block_on(printed_record(&self.graph, id)))?;
        self.records.borrow_mut().insert(id, read.clone());
        Ok(read)
    }

    fn project_title(&self, project: &str) -> Result<Option<String>, ReadError> {
        let id: EntityId = project.parse()?;
        let projects = match self.projects.get() {
            Some(projects) => projects,
            None => {
                let read = self.runtime.block_on(self.graph.projects())?;
                self.projects.get_or_init(|| read.into_iter().map(|project| (project.record, project.name)).collect())
            }
        };
        Ok(projects.get(&id).cloned())
    }
}

/// What `read` tells an answer. A value that does not read is the one record's, and the answer goes on without its
/// line. A read that failed is the store's failure, which every other record would meet.
fn told(read: Result<Option<PrintedRecord>, NotRead>) -> Result<RecordRead, ReadError> {
    match read {
        Ok(Some(record)) => Ok(RecordRead::There(record)),
        Ok(None) => Ok(RecordRead::NotThere),
        Err(NotRead::Value { .. }) => Ok(RecordRead::DoesNotRead),
        Err(failed @ NotRead::Failed { .. }) => Err(failed.into()),
    }
}

#[cfg(test)]
mod tests;
