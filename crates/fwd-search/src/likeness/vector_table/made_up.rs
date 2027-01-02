//! A table of vectors in a folder of its own, and what a second connection sees of its file and does to it.

use super::{AsksTheTable, ModelInOrder, OpenedBy, VectorTable};
use crate::keeping::search_index::made_up::PROJECT;
use crate::made_up_modules::{fingerprint, SharedIndex};
use fwd_core::search_contract::bounds::{CandidateBounds, SearchReach, SearchedKind};
use fwd_core::search_contract::modules::embedded_text::TextHash;
use fwd_core::search_contract::modules::embedder::Fingerprint;
use fwd_core::search_contract::modules::vector::Vector;
use fwd_core::search_contract::modules::vector_index::{NearestVectors, RecordVector, VectorFacts, VectorIndexError};
use rusqlite::{params, Connection};
use std::path::PathBuf;
use std::sync::{Arc, Weak};

/// The numbers of a sound vector, as many as the made-up model gives.
pub(crate) const SOUND: [f32; 8] = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];

/// The hash that [`ScratchTable::write_row`] writes.
const HASH: [u8; 32] = [7; 32];

/// The made-up model of this name, in its place in the order of the models.
pub(crate) fn model(name: &str, ordinal: u32) -> ModelInOrder {
    ModelInOrder { fingerprint: fingerprint(name), ordinal }
}

/// A task of the tests' project, as it is put.
pub(crate) fn task(record: &str, numbers: &[f32]) -> Result<RecordVector, Box<dyn std::error::Error>> {
    let (record, project) = (record.to_owned(), PROJECT.to_owned());
    let facts = VectorFacts { record, text_hash: TextHash([3; 32]), project, kind: SearchedKind::Task };
    Ok(RecordVector { facts, vector: Vector::of(numbers.to_vec())? })
}

/// Puts `index` behind `table`, and gives what is dead once no handle is left to ask it by.
pub(crate) fn put_behind(
    table: &mut VectorTable,
    index: &SharedIndex,
) -> Result<Weak<dyn NearestVectors + Send + Sync>, VectorIndexError> {
    let (filled, asked) = index.halves();
    let left = Arc::downgrade(&asked);
    table.set_index(filled, asked)?;
    Ok(left)
}

/// The records of the tests' project that `asks` gives as the nearest to [`SOUND`], a vector of `counts`.
pub(crate) fn nearest_to_sound(asks: &AsksTheTable) -> Result<Vec<String>, VectorIndexError> {
    let sound = Vector::of(SOUND.to_vec()).ok().flatten().expect("sound numbers give a vector");
    let bounds = CandidateBounds::of(SearchReach::of(PROJECT));
    let near = asks.nearest(&sound, &model("counts", 1).fingerprint, bounds, &[])?;
    Ok(near.candidates.into_iter().map(|candidate| candidate.record).collect())
}

/// The path of a table in a folder that goes when the test ends.
pub(crate) struct ScratchTable {
    pub(crate) path: PathBuf,
    folder: tempfile::TempDir,
}

/// All that a table's file holds.
#[derive(Debug, PartialEq)]
pub(crate) struct InTheFile {
    pub(crate) layout: i32,
    pub(crate) made_by: Vec<ModelInOrder>,
    /// Each row as it stands, by its record.
    pub(crate) rows: Vec<RowInTheFile>,
}

/// A record, the hash of its text, its project, its kind and its numbers.
pub(crate) type RowInTheFile = (String, Vec<u8>, String, String, Option<Vec<u8>>);

impl ScratchTable {
    pub(crate) fn new() -> std::io::Result<ScratchTable> {
        let folder = tempfile::tempdir()?;
        Ok(ScratchTable { path: folder.path().join("vectors.sqlite"), folder })
    }

    pub(crate) fn in_a_folder_that_is_not_there() -> std::io::Result<ScratchTable> {
        let folder = tempfile::tempdir()?;
        Ok(ScratchTable { path: folder.path().join("not/yet/there/vectors.sqlite"), folder })
    }

    /// The table, opened by a build that has `model`.
    pub(crate) fn open(&self, model: &ModelInOrder) -> VectorTable {
        VectorTable::open(&self.path, model, OpenedBy::ABuildWithTheModel)
    }

    pub(crate) fn another_connection(&self) -> rusqlite::Result<Connection> {
        Connection::open(&self.path)
    }

    /// Writes the row of a task as it is given, whether or not `numbers` are a vector's.
    pub(crate) fn write_row(&self, record: &str, numbers: Option<&[f32]>) -> rusqlite::Result<()> {
        let numbers: Option<Vec<u8>> = numbers.map(|numbers| numbers.iter().flat_map(|n| n.to_le_bytes()).collect());
        self.another_connection()?.execute(
            "INSERT INTO vector (record, text_hash, project, kind, numbers) VALUES (?1, ?2, 'project-a', 'task', ?3)",
            params![record, HASH, numbers],
        )?;
        Ok(())
    }

    /// Writes one other byte into the page that begins the index of the records, where it names `task-a`. Every
    /// row and every page can still be read, and only SQLite's own check sees that the index is not level with the
    /// rows. The table is not open meanwhile.
    pub(crate) fn damage_the_index_of_the_records(&self) -> Result<(), Box<dyn std::error::Error>> {
        let conn = self.another_connection()?;
        let page_size: usize = conn.pragma_query_value(None, "page_size", |row| row.get(0))?;
        let of_the_index = "SELECT rootpage FROM sqlite_schema WHERE type = 'index' AND tbl_name = 'vector'";
        let page: usize = conn.query_row(of_the_index, [], |row| row.get(0))?;
        // What was written last goes from the log into the file.
        drop(conn);
        let mut bytes = self.bytes()?;
        let page = &mut bytes[(page - 1) * page_size..page * page_size];
        let named = page.windows(6).position(|at| at == b"task-a").ok_or("the index does not name task-a")?;
        page[named + 5] = b'A';
        Ok(std::fs::write(&self.path, bytes)?)
    }

    /// Fails when `statement`, which is of one record, reads the table by anything but that record's key.
    pub(crate) fn assert_read_by_key(&self, statement: &str) -> rusqlite::Result<()> {
        let conn = self.another_connection()?;
        let mut plan = conn.prepare(&format!("EXPLAIN QUERY PLAN {statement}"))?;
        let any = vec!["any"; plan.parameter_count()];
        let steps: Vec<String> =
            plan.query_map(rusqlite::params_from_iter(any), |row| row.get(3))?.collect::<rusqlite::Result<_>>()?;
        assert_eq!(steps, ["SEARCH vector USING INDEX sqlite_autoindex_vector_1 (record=?)"], "{statement}");
        Ok(())
    }

    pub(crate) fn bytes(&self) -> std::io::Result<Vec<u8>> {
        std::fs::read(&self.path)
    }

    /// The names of the files in the folder.
    pub(crate) fn files(&self) -> std::io::Result<Vec<String>> {
        let named = |entry: std::io::Result<std::fs::DirEntry>| Ok(entry?.file_name().to_string_lossy().into_owned());
        std::fs::read_dir(self.folder.path())?.map(named).collect()
    }

    pub(crate) fn in_the_file(&self) -> rusqlite::Result<InTheFile> {
        let conn = self.another_connection()?;
        let made_by = conn
            .prepare("SELECT model, revision, numbers, recipe, ordinal FROM made_by")?
            .query_map([], |row| {
                let (model, revision, numbers, recipe) = (row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?);
                Ok(ModelInOrder { fingerprint: Fingerprint { model, revision, numbers, recipe }, ordinal: row.get(4)? })
            })?
            .collect::<rusqlite::Result<_>>()?;
        let rows = conn
            .prepare("SELECT record, text_hash, project, kind, numbers FROM vector ORDER BY record")?
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(InTheFile { layout: conn.pragma_query_value(None, "user_version", |row| row.get(0))?, made_by, rows })
    }

    /// The records that have a row, by id.
    pub(crate) fn records(&self) -> rusqlite::Result<Vec<String>> {
        Ok(self.in_the_file()?.rows.into_iter().map(|(record, ..)| record).collect())
    }
}
