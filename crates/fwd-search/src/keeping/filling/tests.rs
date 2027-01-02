//! The two indexes kept level: each test hands made-up records in as whoever keeps them current would.

mod batches;
mod could_not_be_read;
mod one_change;
mod prepared;
mod refused;
mod sweeps;
mod table_of_vectors;

use super::*;
use crate::keeping::search_index::handed_in::record::RecordFields;
use crate::keeping::search_index::handed_in::sweep::{Swept, DRIFT_ALLOWED};
use crate::keeping::search_index::made_up::{self, Tested, PROJECT};
use crate::made_up_modules::{ComparesAll, CountsWords};
use fwd_core::search_contract::bounds::{CandidateBounds, SearchReach, SearchedKind};
use fwd_core::search_contract::modules::embedder::EmbedError;
use fwd_core::search_contract::modules::vector_index::NearestVectors;
use std::path::PathBuf;

const NONE: [&str; 0] = [];

/// The two indexes, the second in memory. A filling is opened on them as a process that
/// starts would open one, with nothing known of what waits.
struct Indexes {
    folder: tempfile::TempDir,
    vectors: ComparesAll,
}

impl Indexes {
    fn new() -> std::io::Result<Indexes> {
        Ok(Indexes { folder: tempfile::tempdir()?, vectors: ComparesAll::new("counts") })
    }

    fn search_index(&self) -> PathBuf {
        self.folder.path().join("search.sqlite")
    }

    fn filling(&self) -> Result<Filling<&ComparesAll>, SearchIndexError> {
        Ok(Filling::of(SearchIndex::open(&self.search_index())?, &self.vectors))
    }

    /// The records likeness finds near lanterns in `project`.
    fn near_lanterns(&self, project: &str) -> Result<Vec<String>, Box<dyn std::error::Error>> {
        let query =
            crate::likeness::embedding::embed_query(&mut CountsWords::new("counts"), "lanterns")?.ok_or("a vector")?;
        let bounds = CandidateBounds::of(SearchReach::of(project));
        let near = self.vectors.nearest(&query.vector, &query.made_by, bounds, &[])?;
        Ok(near.candidates.into_iter().map(|candidate| candidate.record).collect())
    }
}

/// Takes `records` through the three steps of a batch.
fn embed<V: FillVectorIndex>(
    filling: &mut Filling<V>,
    embedder: &mut CountsWords,
    records: &[VersionedRecord<'_>],
) -> Result<(), FillingError> {
    let made = filling.batch(records)?.embed(embedder)?;
    filling.put(made)
}

/// Hands every one of `records` in, in a sweep.
fn sweep<V: FillVectorIndex>(filling: &mut Filling<V>, records: &[VersionedRecord<'_>]) -> Result<Swept, FillingError> {
    let mut sweep = filling.sweep(DRIFT_ALLOWED)?;
    for record in records {
        sweep.hand_in(record)?;
    }
    sweep.end()
}

/// The records that wait for a vector, by id. Each has one turn more after it, so the order of their turns
/// is as it was.
fn waits<V: FillVectorIndex>(filling: &mut Filling<V>) -> Vec<String> {
    let mut waits = filling.next_waiting(usize::MAX);
    waits.sort();
    waits
}

/// `record` as it stands after a change to it.
fn changed<'a>(record: VersionedRecord<'a>, version: &'a [u8]) -> VersionedRecord<'a> {
    VersionedRecord { version, ..record }
}

fn with_a_body<'a>(id: &'a str, title: &'a str, what: &'a str) -> VersionedRecord<'a> {
    let fields = RecordFields::Task { title, what, why: "", done_when: "", labels: &[] };
    VersionedRecord { fields, ..made_up::task(id, title) }
}

fn held(record: &str) -> (String, bool) {
    (record.to_owned(), true)
}
