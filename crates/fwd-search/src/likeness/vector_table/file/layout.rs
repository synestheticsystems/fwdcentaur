//! The tables of the file, and the version that says which build laid them out.
//!
//! A change of layout carries every row over, since emptying the file would send every record to the model again
//! for the change of a column. So a layout comes with a step from the one before it, and the file is taken
//! through each step that it lacks.

use crate::keeping::derived_file::Mark;
use rusqlite::{Connection, ErrorCode, Transaction};

/// Marks a SQLite file as fwd's table of vectors ([`Mark`]): the bytes of `fwdv`.
const APPLICATION_ID: i32 = 0x6677_6476;

/// This build's layout. A build that changes a table below counts it up, and adds the step to [`THIS_BUILDS`]
/// that takes a file there with all it holds. So does one that has a new kind of searched record
/// ([`SearchedKind`](fwd_core::search_contract::bounds::SearchedKind)), though its step changes nothing: a build
/// without that kind would take the rows of it for damaged and drop them, and leaves a file of a newer layout alone.
const LAYOUT: i32 = 1;

const TABLES: &str = "
-- One row: whose vectors these are. `ordinal` goes up with each change of the model, and says which of two
-- models is the later.
CREATE TABLE made_by (
    model TEXT NOT NULL, revision TEXT NOT NULL, numbers INTEGER NOT NULL, recipe INTEGER NOT NULL,
    ordinal INTEGER NOT NULL
);
-- One row for each record whose text a model was given. `text_hash` is of the text that the vector was made from,
-- and the text is not kept. `numbers` are 32-bit floats of length one, little-endian, and null for a record whose
-- text gives none. They stand last: a read of the facts then leaves them on the disk.
CREATE TABLE vector (
    record TEXT PRIMARY KEY,
    text_hash BLOB NOT NULL, project TEXT NOT NULL, kind TEXT NOT NULL,
    numbers BLOB
);
";

/// A layout, and the way to it from every older one.
pub(super) struct Layout {
    pub(super) version: i32,
    pub(super) tables: &'static str,
    /// The first takes a file of layout 1 to layout 2, and the last one to this layout.
    pub(super) steps: &'static [Step],
}

/// Takes a file from one layout to the next, with every row it holds.
pub(super) type Step = fn(&Transaction<'_>) -> rusqlite::Result<()>;

pub(super) const THIS_BUILDS: Layout = Layout { version: LAYOUT, tables: TABLES, steps: &[] };

/// Why a file of an older layout is not brought to a newer one. Its transaction is not to be committed then.
#[derive(Debug, thiserror::Error)]
pub(super) enum NotCarriedOver {
    #[error("this build has no way there from that version")]
    NoStep,
    #[error("it held {before} before and {after} after")]
    NotWhole { before: Counted, after: Counted },
    /// A statement of a step cannot be run as it is written, whenever it is tried.
    #[error(transparent)]
    Statement(rusqlite::Error),
    /// What stopped it is no step's doing but the file's or the machine's, as a lock, a full disk or damage.
    #[error(transparent)]
    Sqlite(rusqlite::Error),
}

/// The codes that say a statement is wrong are named. Any other is taken for the file's, since nobody is to be told to
/// delete every vector for what may pass.
impl From<rusqlite::Error> for NotCarriedOver {
    fn from(source: rusqlite::Error) -> NotCarriedOver {
        match source.sqlite_error_code() {
            Some(
                ErrorCode::Unknown
                | ErrorCode::ConstraintViolation
                | ErrorCode::TypeMismatch
                | ErrorCode::TooBig
                | ErrorCode::ApiMisuse
                | ErrorCode::ParameterOutOfRange,
            ) => NotCarriedOver::Statement(source),
            Some(_) => NotCarriedOver::Sqlite(source),
            // The binding's own, as of a value that is not of the type it is read as.
            None => NotCarriedOver::Statement(source),
        }
    }
}

/// How much a file holds, which is the same before and after it is carried over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Counted {
    rows: i64,
    /// The rows that have a vector.
    vectors: i64,
}

impl std::fmt::Display for Counted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} records with {} vectors", self.rows, self.vectors)
    }
}

impl Layout {
    /// By what a file is known for a table of vectors of this layout.
    pub(super) fn mark(&self) -> Mark {
        Mark { application_id: APPLICATION_ID, layout: self.version }
    }

    /// Gives a new file its tables.
    pub(super) fn lay_out(&self, tx: &Transaction<'_>) -> rusqlite::Result<()> {
        tx.execute_batch(self.tables)?;
        self.mark().write(tx)
    }

    /// Takes a file of the older layout `from` through each step to this one, and sees that no row and no vector
    /// was lost on the way.
    pub(super) fn carry_over(&self, tx: &Transaction<'_>, from: i32) -> Result<(), NotCarriedOver> {
        let taken = usize::try_from(from - 1).ok().and_then(|taken| self.steps.get(taken..));
        let steps = taken.filter(|steps| !steps.is_empty()).ok_or(NotCarriedOver::NoStep)?;
        let before = counted(tx)?;
        for step in steps {
            step(tx)?;
        }
        let after = counted(tx)?;
        if after != before {
            return Err(NotCarriedOver::NotWhole { before, after });
        }
        Ok(self.mark().write(tx)?)
    }
}

fn counted(conn: &Connection) -> rusqlite::Result<Counted> {
    conn.query_row("SELECT count(*), count(numbers) FROM vector", [], |row| {
        Ok(Counted { rows: row.get(0)?, vectors: row.get(1)? })
    })
}

#[cfg(test)]
mod tests {
    use super::super::open_as;
    use super::*;
    use crate::keeping::search_index::made_up::Tested;
    use crate::likeness::vector_table::made_up::{model, ScratchTable};
    use crate::likeness::vector_table::{OpenedBy, Opening, VectorTableError};
    use fwd_core::search_contract::bounds::SearchedKind;

    #[test]
    fn another_kind_of_searched_record_needs_another_layout() {
        let words: Vec<&str> = SearchedKind::ALL.into_iter().map(SearchedKind::word).collect();
        let held = (1, vec!["task", "decision", "question", "comment", "intention", "scope"]);
        assert_eq!((LAYOUT, words), held, "count the layout up with a new kind, and then write both here");
    }

    fn adds_a_column(tx: &Transaction<'_>) -> rusqlite::Result<()> {
        tx.execute_batch("ALTER TABLE vector ADD COLUMN part TEXT NOT NULL DEFAULT 'whole'")
    }

    fn loses_a_row(tx: &Transaction<'_>) -> rusqlite::Result<()> {
        adds_a_column(tx)?;
        tx.execute_batch("DELETE FROM vector WHERE record = 'task-blank'")
    }

    fn loses_a_vector(tx: &Transaction<'_>) -> rusqlite::Result<()> {
        adds_a_column(tx)?;
        tx.execute_batch("UPDATE vector SET numbers = NULL WHERE record = 'task-a'")
    }

    fn fails(tx: &Transaction<'_>) -> rusqlite::Result<()> {
        adds_a_column(tx)?;
        tx.execute_batch("ALTER TABLE no_such_table ADD COLUMN part")
    }

    /// A made-up layout after this build's, to which `steps` lead.
    fn next(steps: &'static [Step]) -> Layout {
        Layout { version: LAYOUT + 1, steps, ..THIS_BUILDS }
    }

    /// A table of this build's layout with a row that has a vector and one that has none.
    fn laid_out_by_this_build() -> Result<ScratchTable, Box<dyn std::error::Error>> {
        let scratch = ScratchTable::new()?;
        drop(scratch.open(&model("counts", 1)));
        scratch.write_row("task-a", Some(&[1.0; 8]))?;
        scratch.write_row("task-blank", None)?;
        Ok(scratch)
    }

    /// What opening `scratch` as `layout` comes to, and nothing else of the open file.
    fn opened_as(scratch: &ScratchTable, layout: &Layout) -> Result<Opening, VectorTableError> {
        let opened = open_as(&scratch.path, &model("counts", 1), OpenedBy::ABuildWithTheModel, layout);
        opened.map(|(file, _)| file.opening)
    }

    #[test]
    fn a_table_of_an_older_layout_is_carried_over_with_every_vector_in_place() -> Tested {
        let scratch = laid_out_by_this_build()?;
        let before = scratch.in_the_file()?;
        assert_eq!(opened_as(&scratch, &next(&[adds_a_column]))?, Opening::default(), "nothing is emptied or dropped");
        let after = scratch.in_the_file()?;
        assert_eq!((after.layout, &after.made_by, &after.rows), (LAYOUT + 1, &before.made_by, &before.rows));
        let part: String =
            scratch.another_connection()?.query_row("SELECT DISTINCT part FROM vector", [], |row| row.get(0))?;
        assert_eq!(part, "whole", "and its rows have what the next layout has");
        Ok(())
    }

    #[test]
    fn a_table_that_is_not_whole_once_it_was_carried_over_is_left_as_it_was() -> Tested {
        let steps: [(&'static [Step], &str); 4] = [
            (&[loses_a_row], "it held 2 records with 1 vectors before and 1 records with 1 vectors after"),
            (&[loses_a_vector], "it held 2 records with 1 vectors before and 2 records with 0 vectors after"),
            (&[fails], "no such table"),
            (&[], "this build has no way there from that version"),
        ];
        for (steps, because) in steps {
            let scratch = laid_out_by_this_build()?;
            let before = (scratch.bytes()?, scratch.in_the_file()?);
            match opened_as(&scratch, &next(steps)) {
                Err(VectorTableError::NotCarriedOver { found, built, why, .. }) => {
                    assert_eq!((found, built), (LAYOUT, LAYOUT + 1));
                    assert!(why.contains(because), "{why}");
                }
                other => panic!("{because}: {other:?}"),
            }
            assert!((scratch.bytes()?, scratch.in_the_file()?) == before, "no byte of the file is changed: {because}");
        }
        Ok(())
    }

    /// Finds the disk full, which for SQLite is a file that may have no more pages.
    fn finds_the_disk_full(tx: &Transaction<'_>) -> rusqlite::Result<()> {
        adds_a_column(tx)?;
        let pages: i64 = tx.pragma_query_value(None, "page_count", |row| row.get(0))?;
        tx.pragma_update_and_check(None, "max_page_count", pages, |_| Ok(()))?;
        tx.execute_batch("CREATE TABLE next (n BLOB); INSERT INTO next VALUES (zeroblob(1000000))")
    }

    /// Meets a lock: another connection holds the file to write it, which is the one that carries the file over.
    fn meets_a_lock(tx: &Transaction<'_>) -> rusqlite::Result<()> {
        adds_a_column(tx)?;
        let another = Connection::open(tx.path().expect("a file has a path"))?;
        another.busy_timeout(std::time::Duration::ZERO)?;
        another.execute("DELETE FROM made_by", []).map(|_| ())
    }

    #[test]
    fn a_full_disk_and_a_lock_that_stop_a_carrying_over_are_told_as_that_and_no_vector_is_to_be_deleted() -> Tested {
        let stopped_by: [(&'static [Step], &str); 2] =
            [(&[finds_the_disk_full], "database or disk is full"), (&[meets_a_lock], "database is locked")];
        for (steps, what) in stopped_by {
            let scratch = laid_out_by_this_build()?;
            let before = (scratch.bytes()?, scratch.in_the_file()?);
            let sentence = opened_as(&scratch, &next(steps)).unwrap_err().to_string();
            let path = scratch.path.display();
            assert_eq!(sentence, format!("the table of vectors {path} could not be read or written: {what}"));
            assert!((scratch.bytes()?, scratch.in_the_file()?) == before, "no byte of the file is changed: {what}");
        }
        Ok(())
    }

    /// Takes the file from its path, as somebody may who tidies the folder. SQLite has it open and goes on.
    fn is_moved_away_meanwhile(tx: &Transaction<'_>) -> rusqlite::Result<()> {
        let path = tx.path().expect("a file has a path");
        std::fs::rename(path, format!("{path}.moved")).expect("the file is there to be moved");
        adds_a_column(tx)
    }

    /// The connection by which the table is read opens the file by its path too.
    #[test]
    fn once_a_table_was_emptied_its_opening_does_not_fail_and_says_so() -> Tested {
        let scratch = laid_out_by_this_build()?;
        let layout = next(&[is_moved_away_meanwhile]);
        let opened = open_as(&scratch.path, &model("later", 2), OpenedBy::ABuildWithTheModel, &layout);
        let opening = opened.map(|(file, _)| file.opening)?;
        let emptied_of = Some(model("counts", 1).fingerprint);
        assert_eq!(opening, Opening { emptied_of, rows_dropped: 0 });
        Ok(())
    }

    #[test]
    fn a_damaged_table_of_an_older_layout_is_not_carried_over() -> Tested {
        let scratch = laid_out_by_this_build()?;
        // A step reads the rows alone, and they are sound. The damage is seen only by SQLite's own check.
        scratch.damage_the_index_of_the_records()?;
        let before = scratch.bytes()?;
        let opened = opened_as(&scratch, &next(&[adds_a_column]));
        assert!(matches!(opened, Err(VectorTableError::Damaged { .. })), "{opened:?}");
        assert!(scratch.bytes()? == before, "no byte of the file is changed");
        Ok(())
    }

    #[test]
    fn a_table_with_a_layout_from_before_the_first_is_not_taken_for_a_new_one() -> Tested {
        let scratch = laid_out_by_this_build()?;
        scratch.another_connection()?.pragma_update(None, "user_version", 0)?;
        let opened = opened_as(&scratch, &next(&[adds_a_column]));
        assert!(matches!(opened, Err(VectorTableError::NotCarriedOver { .. })), "{opened:?}");
        assert_eq!(scratch.in_the_file()?.rows.len(), 2);
        Ok(())
    }
}
