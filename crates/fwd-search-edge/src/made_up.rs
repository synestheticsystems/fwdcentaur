//! Records and vectors that the tests make up, and the index they are put into.

use crate::opening::{open_anew, Opened};
use crate::OpeningError;
use fwd_core::search_contract::bounds::SearchedKind;
use fwd_core::search_contract::embedded_text::TextHash;
use fwd_core::search_contract::embedder::Fingerprint;
use fwd_core::search_contract::vector::Vector;
use fwd_core::search_contract::vector_index::{RecordVector, VectorFacts};
use std::io;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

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

/// A vector of `numbers` numbers, another one for each `place` under a thousand.
pub(crate) fn a_vector(numbers: usize, place: usize) -> Option<Vector> {
    let (across, along) = (place as f32 * 0.002).sin_cos();
    Vector::of((0..numbers).map(|number| if number % 2 == 0 { along } else { across }).collect()).ok().flatten()
}

/// A record as it is put, with a vector.
pub(crate) fn a_row(record: &str, project: &str, kind: SearchedKind) -> RecordVector {
    let place = record.bytes().fold(0, |place, byte| (place * 31 + usize::from(byte)) % 1_000);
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
