//! Records and vectors that the tests make up, and the index they are put into.

use crate::opening::{open_anew, Opened, OpeningError};
use fwd_core::search_contract::bounds::{CandidateBounds, SearchReach, SearchedKind};
use fwd_core::search_contract::modules::embedded_text::TextHash;
use fwd_core::search_contract::modules::embedder::Fingerprint;
use fwd_core::search_contract::modules::vector::Vector;
#[cfg(debug_assertions)]
use fwd_core::search_contract::modules::vector_index::VectorIndexError;
use fwd_core::search_contract::modules::vector_index::{RecordVector, VectorFacts};
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tempfile::TempDir;

/// For how long a thread may take to come to a place where it is held, or to give an answer, and a disk to give back
/// what was removed from it.
pub(crate) const LONG_ENOUGH: Duration = Duration::from_secs(60);

/// How many numbers a made-up vector has.
pub(crate) const NUMBERS: usize = 8;

/// The fingerprint that an index is made for.
pub(crate) fn made_by() -> Fingerprint {
    Fingerprint::of_model("made-up", "1", NUMBERS)
}

pub(crate) fn opened_in(folder: &Path) -> Result<Opened, OpeningError> {
    open_anew(folder, &made_by())
}

/// The path of a folder for an index, in a temporary one that holds its lock too and goes with this value.
pub(crate) struct MadeUpFolder {
    path: PathBuf,
    _around: TempDir,
}

impl MadeUpFolder {
    pub fn new() -> io::Result<MadeUpFolder> {
        let around = tempfile::tempdir()?;
        Ok(MadeUpFolder { path: around.path().join("index"), _around: around })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// Every file in `folder`, by its path, with what it holds.
pub(crate) fn everything_in(folder: &Path) -> io::Result<BTreeMap<PathBuf, Vec<u8>>> {
    let mut files = BTreeMap::new();
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path.is_dir() {
            files.extend(everything_in(&path)?);
        } else {
            files.insert(path.clone(), fs::read(path)?);
        }
    }
    Ok(files)
}

/// Whether a call came to the error that a test staged in the database.
#[cfg(debug_assertions)]
pub(crate) fn says_the_staged_fault<T>(came_to: Result<T, VectorIndexError>) -> bool {
    let Err(VectorIndexError::Failed { cause: Some(cause), .. }) = came_to else { return false };
    cause.to_string().contains(crate::database::staged::SAID)
}

/// Whether a call came to the system's refusal that a test staged in the database.
#[cfg(debug_assertions)]
pub(crate) fn says_the_staged_refusal<T>(came_to: Result<T, VectorIndexError>) -> bool {
    let Err(VectorIndexError::RefusedByTheSystem { cause, .. }) = came_to else { return false };
    cause.to_string().contains(crate::database::staged::SAID)
}

/// Whether a call came to the want of room that a test staged in the database.
#[cfg(debug_assertions)]
pub(crate) fn says_the_staged_want_of_room<T>(came_to: Result<T, VectorIndexError>) -> bool {
    let Err(VectorIndexError::NoRoom { cause, .. }) = came_to else { return false };
    cause.to_string().contains(crate::database::staged::SAID)
}

/// A vector of `numbers` numbers, another one for each `place` under a thousand.
pub(crate) fn a_vector(numbers: usize, place: usize) -> Option<Vector> {
    let (across, along) = (place as f32 * 0.002).sin_cos();
    Vector::of((0..numbers).map(|number| if number % 2 == 0 { along } else { across }).collect()).ok().flatten()
}

/// A record as it is put, with a vector.
pub(crate) fn a_row(record: &str, project: &str, kind: SearchedKind) -> RecordVector {
    a_row_at(record.bytes().fold(0, |place, byte| (place * 31 + usize::from(byte)) % 1_000), record, project, kind)
}

/// A record as it is put, with the vector of `place`. The higher that is, up to a thousand, the less alike is the
/// vector to that of place 0.
pub(crate) fn a_row_at(place: usize, record: &str, project: &str, kind: SearchedKind) -> RecordVector {
    RecordVector { vector: a_vector(NUMBERS, place), ..without_a_vector(record, project, kind) }
}

pub(crate) fn without_a_vector(record: &str, project: &str, kind: SearchedKind) -> RecordVector {
    let (record, project) = (record.to_owned(), project.to_owned());
    RecordVector { facts: VectorFacts { record, text_hash: TextHash([7; 32]), project, kind }, vector: None }
}

/// The tasks of one project by the numbers of `which`, each with a vector.
pub(crate) fn tasks(which: std::ops::Range<usize>) -> Vec<RecordVector> {
    which.map(|number| a_row(&format!("task-{number:04}"), "project-a", SearchedKind::Task)).collect()
}

/// The bounds of an ask in `project`, or in every project where it is none, for `kinds`.
pub(crate) fn bounds<'a>(project: Option<&'a str>, kinds: &'a [SearchedKind]) -> CandidateBounds<'a> {
    let reach = project.map_or(SearchReach::of("project-a").widened(), SearchReach::of);
    CandidateBounds { kinds, ..CandidateBounds::of(reach) }
}
