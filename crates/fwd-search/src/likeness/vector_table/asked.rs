//! Asking the table: whose vectors it holds, the vector of one record, and the nearest, for which it asks the index
//! behind it.
//!
//! The table never compares a query with its vectors itself, however few it holds: it would have to read them all
//! from the disk for each search. While no index stands behind it, it says why it may not be asked for the nearest.

use super::behind::{for_two, IndexBehind, IndexToAsk};
use super::error::vector_index_error;
use super::file::{made_by, row};
use super::VectorTableError;
use fwd_core::search_contract::bounds::CandidateBounds;
use fwd_core::search_contract::modules::embedder::Fingerprint;
use fwd_core::search_contract::modules::vector::Vector;
use fwd_core::search_contract::modules::vector_index::{
    Nearest, NearestVectors, ReadBack, VectorIndexError, VectorIndexState,
};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// What any number of searches ask a table by, from any thread. It stays good when the table is closed and opened
/// again, and when an index behind it is let go and another is put there, and it answers as the table stands at
/// that moment.
///
/// One that outlives its table reads nothing more. The file may be another process's to fill by then, and nobody
/// brings what this handle would read level with the store.
#[derive(Clone)]
pub struct AsksTheTable(Arc<Mutex<SharedByTheHandles>>);

/// What all handles of a table share: the table's file, by which they read, and the index behind the table. One of
/// them reads at a time, since a read of one record by its key is short. The index is only taken from here and is
/// asked without the lock.
pub(super) struct SharedByTheHandles {
    file: FileToAsk,
    pub(super) behind: IndexBehind,
}

/// The table's file, as the handles find it.
pub(super) enum FileToAsk {
    /// The file at `path`, by a connection that only reads.
    Open {
        conn: Connection,
        path: PathBuf,
    },
    Closed(Arc<VectorTableError>),
}

impl AsksTheTable {
    pub(super) fn of(file: FileToAsk) -> AsksTheTable {
        AsksTheTable(Arc::new(Mutex::new(SharedByTheHandles { file, behind: IndexBehind::default() })))
    }

    /// Has every handle find `file` from now on, and no index behind it.
    pub(super) fn now_find(&self, file: FileToAsk) {
        let index = {
            let mut shared = self.shared();
            shared.file = file;
            shared.behind.let_go()
        };
        // Without the lock, since an index may take its time to close.
        drop(index);
    }

    /// Whatever changes under the lock changes in single steps, each of which leaves it sound, so it is sound after
    /// a panic too.
    pub(super) fn shared(&self) -> MutexGuard<'_, SharedByTheHandles> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Asks `index`, which was taken from behind the table, and lets it go if it fails.
    ///
    /// It is asked without the lock. Otherwise the table could let no index go before the searches under way had
    /// ended, and searches would wait for one another.
    fn ask<T>(
        &self,
        index: IndexToAsk,
        ask: impl FnOnce(&dyn NearestVectors) -> Result<T, VectorIndexError>,
    ) -> Result<T, VectorIndexError> {
        let failure = match ask(&*index) {
            // An answer, or a refusal by the index itself, which says nothing against it.
            answered @ (Ok(_) | Err(VectorIndexError::NotReady(_) | VectorIndexError::AnotherModels { .. })) => {
                return answered;
            }
            Err(failure) => failure,
        };
        let (kept, given) = for_two(failure);
        let wake = self.shared().behind.failed_an_ask(&index, kept);
        // Whoever brings an index back waits until the last handle of the old one is gone. The failure is kept by
        // then, and the handle is gone before anyone is woken to look.
        drop(index);
        if let Some(wake) = wake {
            wake();
        }
        Err(given)
    }

    /// Runs `work`, all of whose reads are of one state of the file, and gives the error of a closed table.
    fn reading<T>(&self, work: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Result<T, VectorIndexError> {
        let shared = self.shared();
        let (conn, path) = match &shared.file {
            FileToAsk::Open { conn, path } => (conn, path),
            FileToAsk::Closed(why) => return Err(vector_index_error(Arc::clone(why))),
        };
        let read = |conn: &Connection| {
            let tx = Transaction::new_unchecked(conn, TransactionBehavior::Deferred)?;
            let read = work(&tx)?;
            tx.commit()?;
            Ok(read)
        };
        read(conn).map_err(|source| vector_index_error(Arc::new(VectorTableError::of_sqlite(path, source))))
    }
}

impl NearestVectors for AsksTheTable {
    /// The state of the index behind the table, with whose vectors the table holds.
    fn state(&self) -> Result<VectorIndexState, VectorIndexError> {
        let fingerprint = self.reading(made_by::held)?.fingerprint;
        let index = self.shared().behind.to_ask();
        let not_ready = match index {
            Ok(index) => self.ask(index, |index| index.state())?.not_ready,
            Err(nothing_behind_it) => Some(nothing_behind_it.to_owned()),
        };
        Ok(VectorIndexState { not_ready, fingerprint })
    }

    fn nearest(
        &self,
        to: &Vector,
        made_by: &Fingerprint,
        within: CandidateBounds<'_>,
        left_out: &[&str],
    ) -> Result<Nearest, VectorIndexError> {
        let index = {
            let shared = self.shared();
            if let FileToAsk::Closed(why) = &shared.file {
                return Err(vector_index_error(Arc::clone(why)));
            }
            shared.behind.to_ask_for_the_nearest(to, made_by)?
        };
        self.ask(index, |index| index.nearest(to, made_by, within, left_out))
    }

    /// From the table itself, whatever stands behind it. A row that was damaged since the table was opened gives
    /// none, as the row of a record without a vector does.
    fn vector_of(&self, record: &str, made_by: &Fingerprint) -> Result<Option<Vector>, VectorIndexError> {
        self.reading_vectors_of(made_by, |conn| {
            let mut row_of = conn.prepare_cached(row::ROW_OF)?;
            let read = row_of.query_row([record], |row| row::read(row, made_by.numbers)).optional()?;
            Ok(read.and_then(Result::ok).and_then(|row| row.vector))
        })
    }

    /// From the table itself too, and a row that is damaged is told from one that is not there.
    fn read_back(&self, records: &[&str], made_by: &Fingerprint) -> Result<Vec<ReadBack>, VectorIndexError> {
        self.reading_vectors_of(made_by, |conn| {
            let mut row_of = conn.prepare_cached(row::ROW_OF)?;
            let of_one = |record: &&str| {
                let read = row_of.query_row([record], |row| row::numbers(row, made_by.numbers)).optional()?;
                Ok(match read {
                    Some(Ok(Some(numbers))) => ReadBack::Numbers(numbers),
                    Some(Ok(None)) | None => ReadBack::NotHeld,
                    Some(Err(row::Damaged)) => ReadBack::CannotBeRead("its row in the table is damaged".to_owned()),
                })
            };
            records.iter().map(of_one).collect()
        })
    }
}

impl AsksTheTable {
    /// Runs `work`, which reads vectors, and refuses in the same read where the table does not hold those of `made_by`.
    fn reading_vectors_of<T>(
        &self,
        made_by: &Fingerprint,
        work: impl FnOnce(&Connection) -> rusqlite::Result<T>,
    ) -> Result<T, VectorIndexError> {
        let of_this_model = self.reading(|conn| {
            let held = made_by::held(conn)?.fingerprint;
            if held != *made_by {
                return Ok(Err(held));
            }
            work(conn).map(Ok)
        })?;
        of_this_model.map_err(|held| {
            let (held, asked) = (Box::new(held), Box::new(made_by.clone()));
            VectorIndexError::AnotherModels { held, asked }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keeping::search_index::made_up::Tested;
    use crate::likeness::nearest_records::LikenessFailure;
    use crate::likeness::vector_table::made_up::{model, nearest_to_sound, ScratchTable, SOUND};
    use fwd_core::search_contract::likeness::LikenessOff;

    /// A table that was made for `counts`, a build's first model, with one task that has a vector and one that has
    /// none.
    fn two_tasks() -> Result<ScratchTable, Box<dyn std::error::Error>> {
        let scratch = ScratchTable::new()?;
        drop(scratch.open(&model("counts", 1)));
        scratch.write_row("task-a", Some(&SOUND))?;
        scratch.write_row("task-blank", None)?;
        Ok(scratch)
    }

    fn sound() -> Result<Vector, Box<dyn std::error::Error>> {
        Ok(Vector::of(SOUND.to_vec())?.ok_or("a vector")?)
    }

    #[test]
    fn a_table_with_nothing_behind_it_gives_a_vector_and_says_why_it_gives_none_of_the_nearest() -> Tested {
        let scratch = two_tasks()?;
        let counts = model("counts", 1);
        let table = scratch.open(&counts);
        let asks = table.asks();
        let state = asks.state()?;
        assert_eq!(state.fingerprint, counts.fingerprint);
        let because = state.not_ready.ok_or("it may not be asked")?;
        match nearest_to_sound(&asks) {
            Err(refused @ VectorIndexError::NotReady(_)) => {
                assert_eq!(refused.to_string(), format!("the vector index {because}"));
            }
            other => panic!("nothing behind it finds the nearest: {other:?}"),
        }
        assert_eq!(asks.vector_of("task-a", &counts.fingerprint)?, Some(sound()?));
        assert_eq!(asks.vector_of("task-blank", &counts.fingerprint)?, None);
        assert_eq!(asks.vector_of("not-held", &counts.fingerprint)?, None);
        Ok(())
    }

    #[test]
    fn a_row_that_is_damaged_after_the_opening_is_taken_as_none_and_said_to_be_damaged_when_it_is_read_back() -> Tested
    {
        let scratch = two_tasks()?;
        let counts = model("counts", 1);
        let table = scratch.open(&counts);
        for damage in ["numbers = x'0000803f'", "numbers = zeroblob(32)", "text_hash = x'01'"] {
            let asks = table.asks();
            scratch.another_connection()?.execute("DELETE FROM vector WHERE record = 'task-a'", [])?;
            scratch.write_row("task-a", Some(&SOUND))?;
            assert_eq!(asks.vector_of("task-a", &counts.fingerprint)?, Some(sound()?));
            let damaged = format!("UPDATE vector SET {damage} WHERE record = 'task-a'");
            scratch.another_connection()?.execute(&damaged, [])?;
            assert_eq!(asks.vector_of("task-a", &counts.fingerprint)?, None, "{damage}");
            let read_back = asks.read_back(&["task-a", "task-blank", "not-held"], &counts.fingerprint)?;
            let [ReadBack::CannotBeRead(why), ReadBack::NotHeld, ReadBack::NotHeld] = &read_back[..] else {
                panic!("{damage}: {read_back:?}");
            };
            assert!(why.contains("damaged"), "{why}");
        }
        Ok(())
    }

    #[test]
    fn a_vector_is_given_only_for_the_model_that_the_file_names_in_the_same_read() -> Tested {
        let scratch = two_tasks()?;
        let counts = model("counts", 1);
        let table = scratch.open(&counts);
        let asks = table.asks();
        scratch.another_connection()?.execute("UPDATE made_by SET model = 'other'", [])?;
        match asks.vector_of("task-a", &counts.fingerprint) {
            Err(VectorIndexError::AnotherModels { held, asked }) => {
                assert_eq!((*held, *asked), (model("other", 1).fingerprint, counts.fingerprint));
            }
            other => panic!("the file holds another model's: {other:?}"),
        }
        assert_eq!(asks.vector_of("task-a", &model("other", 1).fingerprint)?, Some(sound()?));
        Ok(())
    }

    #[test]
    fn each_ask_of_a_closed_table_gives_the_word_that_its_reason_has() -> Tested {
        let another_models = two_tasks()?;
        another_models.another_connection()?.execute("UPDATE made_by SET model = 'later', ordinal = 2", [])?;
        let newer_layout = two_tasks()?;
        newer_layout.another_connection()?.pragma_update(None, "user_version", 2)?;
        let counts = model("counts", 1);
        for (scratch, word) in
            [(another_models, LikenessOff::AnotherModelsVectors), (newer_layout, LikenessOff::VectorIndexFailed)]
        {
            let table = scratch.open(&counts);
            let why = table.opening().map(|_| ()).map_err(|why| why.to_string());
            let asks = table.asks();
            for refused in [
                asks.state().map(|_| ()),
                nearest_to_sound(&asks).map(|_| ()),
                asks.vector_of("task-a", &counts.fingerprint).map(|_| ()),
            ] {
                let refused = refused.err().ok_or("a closed table answers nothing")?;
                if word == LikenessOff::VectorIndexFailed {
                    assert_eq!(Err(refused.to_string()), why, "with the sentence of the table");
                }
                assert_eq!(LikenessFailure::from(refused).word(), word);
            }
        }
        Ok(())
    }

    #[test]
    fn a_handle_that_was_given_out_goes_on_when_the_table_is_closed_and_opened_again() -> Tested {
        let scratch = two_tasks()?;
        let counts = model("counts", 1);
        let mut table = scratch.open(&counts);
        let handles = [table.asks(), table.asks().clone()];
        table.close(VectorIndexError::failed("the disk is gone", "gone"));
        for asks in &handles {
            let refused = asks.vector_of("task-a", &counts.fingerprint).map_err(|error| error.to_string());
            assert!(refused.as_ref().is_err_and(|error| error.contains("the disk is gone")), "{refused:?}");
        }
        table.open_again().map_err(|why| why.to_string())?;
        for asks in &handles {
            assert_eq!(asks.vector_of("task-a", &counts.fingerprint)?, Some(sound()?));
        }
        Ok(())
    }

    #[test]
    fn a_handle_that_outlives_its_table_reads_nothing_more_and_keeps_no_file_open() -> Tested {
        let scratch = two_tasks()?;
        let counts = model("counts", 1);
        let table = scratch.open(&counts);
        let asks = table.asks();
        assert_eq!(asks.vector_of("task-a", &counts.fingerprint)?, Some(sound()?));
        drop(table);
        for refused in [
            asks.state().map(|_| ()),
            nearest_to_sound(&asks).map(|_| ()),
            asks.vector_of("task-a", &counts.fingerprint).map(|_| ()),
        ] {
            let refused = refused.err().ok_or("nobody keeps the table any more")?;
            assert!(refused.to_string().contains("is no longer kept"), "{refused}");
            assert_eq!(LikenessFailure::from(refused).word(), LikenessOff::VectorIndexFailed);
        }
        let mut files = scratch.files()?;
        files.sort();
        assert_eq!(files, ["vectors.sqlite", "vectors.sqlite.lock"], "the last to close it brought the log into it");
        Ok(())
    }

    #[test]
    fn a_handle_is_cloned_and_shared_between_threads() {
        fn shared<T: Clone + Send + Sync>() {}
        shared::<AsksTheTable>();
    }
}
