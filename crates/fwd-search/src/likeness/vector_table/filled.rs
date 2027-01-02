//! Filling the table: it is filled as every vector index is, though it finds nothing near by itself.
//!
//! What waits for the model is what the table lacks, whatever an index behind it holds. So a write gives an error
//! only where the table itself could not be written, and nothing reaches the index then. What the table has taken
//! is passed on (`behind.rs`).

use super::error::vector_index_error;
use super::file::row;
use super::{VectorTable, VectorTableError};
use fwd_core::search_contract::bounds::SearchedKind;
use fwd_core::search_contract::modules::embedder::Fingerprint;
use fwd_core::search_contract::modules::vector_index::{FillVectorIndex, RecordVector, VectorFacts, VectorIndexError};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use std::sync::Arc;

const HELD: &str = "SELECT record, text_hash, project, kind FROM vector";
const HELD_FOR: &str = "SELECT record, text_hash, project, kind FROM vector WHERE record = ?1";
const PUT: &str =
    "INSERT OR REPLACE INTO vector (record, text_hash, project, kind, numbers) VALUES (?1, ?2, ?3, ?4, ?5)";
const CHANGE_FACTS: &str = "UPDATE vector SET project = ?2, kind = ?3 WHERE record = ?1";
const TAKE_OUT: &str = "DELETE FROM vector WHERE record = ?1";

/// A closed table holds nothing, and takes every write without doing it and without an error. Whoever keeps the
/// words of the records level hands both in with one call, and the words are to go on. So nothing that was handed
/// in while the table was closed is in it, and whoever opens it again sweeps afterwards.
impl FillVectorIndex for VectorTable {
    /// Those that its file holds, whichever model a build without one named as it opened it. For a closed table it
    /// is the model that it was to be opened for.
    fn fingerprint(&self) -> &Fingerprint {
        match &self.file {
            Ok(file) => &file.fingerprint,
            Err(_) => &self.model.fingerprint,
        }
    }

    /// A row that was damaged since the table was opened is not among them, so its record waits for a vector and
    /// is put again.
    fn held(&self) -> Result<Vec<VectorFacts>, VectorIndexError> {
        self.reading(|conn| {
            let mut held = Vec::new();
            for facts in conn.prepare_cached(HELD)?.query_map([], row::facts)? {
                held.extend(facts?.ok());
            }
            Ok(held)
        })
    }

    fn held_for(&self, record: &str) -> Result<Option<VectorFacts>, VectorIndexError> {
        self.reading(|conn| {
            let held = conn.prepare_cached(HELD_FOR)?.query_row([record], row::facts).optional()?;
            Ok(held.and_then(Result::ok))
        })
    }

    fn put(&mut self, made: &[RecordVector]) -> Result<(), VectorIndexError> {
        self.writing(|tx| {
            let mut put = tx.prepare_cached(PUT)?;
            for RecordVector { facts: VectorFacts { record, text_hash, project, kind }, vector } in made {
                let numbers = vector.as_ref().map(row::numbers_as_held);
                put.execute(params![record, text_hash.0, project, kind.word(), numbers])?;
            }
            Ok(())
        })?;
        self.pass_on(|index| index.put(made));
        Ok(())
    }

    fn change_facts(&mut self, record: &str, project: &str, kind: SearchedKind) -> Result<(), VectorIndexError> {
        self.writing(|tx| tx.prepare_cached(CHANGE_FACTS)?.execute(params![record, project, kind.word()]).map(|_| ()))?;
        self.pass_on(|index| index.change_facts(record, project, kind));
        Ok(())
    }

    fn take_out(&mut self, records: &[&str]) -> Result<(), VectorIndexError> {
        self.writing(|tx| {
            let mut take_out = tx.prepare_cached(TAKE_OUT)?;
            records.iter().try_for_each(|record| take_out.execute([record]).map(|_| ()))
        })?;
        self.pass_on(|index| index.take_out(records));
        Ok(())
    }

    /// The table itself needs nothing, so it gives no error.
    fn prepare(&mut self) -> Result<(), VectorIndexError> {
        self.pass_on(|index| index.prepare());
        Ok(())
    }
}

impl VectorTable {
    /// What `work` reads of an open table, which nothing but this one writes, and nothing of a closed one.
    pub(super) fn reading<T: Default>(
        &self,
        work: impl FnOnce(&Connection) -> rusqlite::Result<T>,
    ) -> Result<T, VectorIndexError> {
        let Ok(file) = &self.file else { return Ok(T::default()) };
        work(&file.conn).map_err(|source| self.failed(source))
    }

    /// Runs `work`, which writes, in one transaction of an open table, and not at all on a closed one.
    fn writing(&mut self, work: impl FnOnce(&Transaction<'_>) -> rusqlite::Result<()>) -> Result<(), VectorIndexError> {
        let Ok(file) = &mut self.file else { return Ok(()) };
        let write = |conn: &mut Connection| {
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            work(&tx)?;
            tx.commit()
        };
        write(&mut file.conn).map_err(|source| self.failed(source))
    }

    fn failed(&self, source: rusqlite::Error) -> VectorIndexError {
        vector_index_error(Arc::new(VectorTableError::of_sqlite(&self.path, source)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keeping::search_index::made_up::Tested;
    use crate::likeness::vector_table::made_up::{model, task, ScratchTable, SOUND};
    use crate::likeness::vector_table::{ModelInOrder, OpenedBy, Opening};
    use fwd_core::search_contract::modules::vector_index::NearestVectors;

    /// The filling half of the contract's suite, on a table with nothing behind it.
    mod with_nothing_behind_it {
        use super::*;

        fn filled(made_by: &Fingerprint, scenario: &mut dyn FnMut(&mut dyn FillVectorIndex)) {
            let scratch = ScratchTable::new().expect("a folder of its own");
            let mut table = scratch.open(&ModelInOrder { fingerprint: made_by.clone(), ordinal: 1 });
            assert!(table.opening().is_ok(), "a closed one holds nothing: {:?}", table.opening());
            scenario(&mut table);
        }

        fwd_core::vector_index_suite!(filling: filled);
    }

    #[test]
    fn what_was_put_is_there_after_the_table_is_opened_again_with_its_numbers_unchanged() -> Tested {
        let scratch = ScratchTable::new()?;
        let counts = model("counts", 1);
        let thirds = task("task-a", &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0])?;
        let put = [thirds.clone(), task("task-blank", &[0.0; 8])?];
        let mut table = scratch.open(&counts);
        table.put(&put)?;
        let read = table.asks().vector_of("task-a", &counts.fingerprint)?;
        drop(table);

        let table = scratch.open(&counts);
        assert_eq!(table.opening().map_err(|why| why.to_string())?, &Opening::default(), "no row is dropped");
        assert_eq!(table.held()?, put.map(|row| row.facts));
        let vector = thirds.vector.ok_or("a vector")?;
        let bytes: Vec<u8> = vector.numbers().iter().flat_map(|number| number.to_le_bytes()).collect();
        let numbers = |record: usize| Ok::<_, rusqlite::Error>(scratch.in_the_file()?.rows.swap_remove(record).4);
        assert_eq!(numbers(0)?, Some(bytes), "bit for bit");
        assert_eq!(numbers(1)?, None);
        assert_eq!(table.asks().vector_of("task-a", &counts.fingerprint)?, read);
        assert!((read.ok_or("a vector")?.likeness(&vector) - 1.0).abs() < 1e-6);
        Ok(())
    }

    #[test]
    fn a_write_that_has_no_room_leaves_the_table_as_it_was_and_is_an_error_of_the_table() -> Tested {
        let scratch = ScratchTable::new()?;
        let mut table = scratch.open(&model("counts", 1));
        table.put(&[task("task-a", &SOUND)?])?;
        let before = scratch.in_the_file()?;
        let conn = table.file.as_ref().map(|file| &file.conn).map_err(|why| why.to_string())?;
        let pages: i64 = conn.pragma_query_value(None, "page_count", |row| row.get(0))?;
        conn.pragma_update_and_check(None, "max_page_count", pages, |_| Ok(()))?;

        let many: Vec<_> = (0..1_000).map(|n| task(&format!("task-{n:04}"), &SOUND)).collect::<Result<_, _>>()?;
        let failed = table.put(&many);
        let sentence = format!("the table of vectors {} could not be read or written", scratch.path.display());
        let Err(VectorIndexError::NoRoom { what, .. }) = failed else { panic!("it came to {failed:?}") };
        assert!(what.starts_with(&sentence), "{what}");
        assert_eq!(scratch.in_the_file()?, before, "none of the many is there");
        assert_eq!(table.held()?.len(), 1, "and the table goes on");
        Ok(())
    }

    /// As SQLite itself gives the two: of a file that it may only read, and of one that it may not open.
    #[test]
    fn a_write_and_an_opening_that_the_system_refuses_say_so() -> Tested {
        let scratch = ScratchTable::new()?;
        let mut table = scratch.open(&model("counts", 1));
        let conn = table.file.as_ref().map(|file| &file.conn).map_err(|why| why.to_string())?;
        conn.pragma_update(None, "query_only", true)?;
        let refused = table.put(&[task("task-a", &SOUND)?]);
        assert!(matches!(refused, Err(VectorIndexError::RefusedByTheSystem { .. })), "{refused:?}");

        let scratch = ScratchTable::new()?;
        std::fs::create_dir(&scratch.path)?;
        let table = scratch.open(&model("counts", 1));
        let refused = table.asks().vector_of("task-a", &model("counts", 1).fingerprint);
        assert!(matches!(refused, Err(VectorIndexError::RefusedByTheSystem { .. })), "{refused:?}");
        Ok(())
    }

    #[test]
    fn one_record_is_read_and_written_by_its_key_and_not_by_a_scan_of_the_table() -> Tested {
        let scratch = ScratchTable::new()?;
        drop(scratch.open(&model("counts", 1)));
        for statement in [HELD_FOR, CHANGE_FACTS, TAKE_OUT, row::ROW_OF] {
            scratch.assert_read_by_key(statement)?;
        }
        Ok(())
    }

    #[test]
    fn a_row_whose_facts_are_damaged_after_the_opening_is_not_held_and_is_put_again() -> Tested {
        let scratch = ScratchTable::new()?;
        let mut table = scratch.open(&model("counts", 1));
        let rows = [task("task-a", &SOUND)?, task("task-b", &SOUND)?];
        table.put(&rows)?;
        scratch.another_connection()?.execute("UPDATE vector SET kind = 'ledger' WHERE record = 'task-a'", [])?;
        assert_eq!(table.held()?, [rows[1].facts.clone()]);
        assert_eq!(table.held_for("task-a")?, None);
        table.put(&rows[..1])?;
        assert_eq!(table.held_for("task-a")?.as_ref(), Some(&rows[0].facts));
        Ok(())
    }

    #[test]
    fn a_table_that_a_build_without_a_model_opened_says_whose_vectors_its_file_holds() -> Tested {
        let scratch = ScratchTable::new()?;
        scratch.open(&model("held", 2)).put(&[task("task-a", &SOUND)?])?;
        let mut table = VectorTable::open(&scratch.path, &model("named", 3), OpenedBy::ABuildWithoutAModel);
        assert_eq!(table.fingerprint(), &model("held", 2).fingerprint);
        table.close(VectorIndexError::failed("the disk is gone", "gone"));
        assert_eq!(table.fingerprint(), &model("named", 3).fingerprint);
        Ok(())
    }

    #[test]
    fn a_closed_table_takes_every_write_without_doing_it_and_holds_nothing() -> Tested {
        let scratch = ScratchTable::new()?;
        let mut table = scratch.open(&model("counts", 1));
        table.put(&[task("task-a", &SOUND)?])?;
        let before = scratch.in_the_file()?;
        table.close(VectorIndexError::failed("the disk is gone", "gone"));
        table.put(&[task("task-b", &SOUND)?])?;
        table.change_facts("task-a", "project-b", SearchedKind::Task)?;
        table.take_out(&["task-a"])?;
        table.prepare()?;
        assert_eq!((table.held()?, table.held_for("task-a")?), (vec![], None));
        assert_eq!(scratch.in_the_file()?, before);
        Ok(())
    }
}
