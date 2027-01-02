//! Writing the full-text index: a record's words, and the filling of the whole table again once its
//! count of rows has drifted.
//!
//! `bm25` weighs how rare a word is by how many rows the table has, and the table counts that by
//! itself. The SQLite this crate builds on adds a row to the count for every row written and never
//! takes one from it in a table without its text (`contentless_delete`): a record edited a hundred
//! times counts as a hundred and one, a record taken out goes on counting, and the more of them
//! there are, the more the words that many records hold weigh beside the rare ones. The count comes
//! right only when the table is emptied and filled anew. So the search index counts the rows that
//! were rewritten or taken out since the last filling, and a sweep, which is handed every record's
//! text, fills the table again once they pass a share of the records and a least count.

mod excerpt;

pub use excerpt::ExcerptError;
pub(crate) use excerpt::Excerpts;

use super::handed_in::record::Searched;
use super::handed_in::sweep::LEAST_DRIFT;
use rusqlite::{params, Connection, Transaction};
use std::collections::HashMap;

/// Writes the words of the record whose row is `n`, in place of those it had when it `was_held`.
pub(super) fn write(tx: &Transaction<'_>, n: i64, searched: &Searched, was_held: bool) -> rusqlite::Result<()> {
    if was_held {
        count_one_gone(tx)?;
    }
    tx.prepare_cached("INSERT OR REPLACE INTO words (rowid, title, body) VALUES (?1, ?2, ?3)")?.execute(params![
        n,
        searched.title,
        searched.body
    ])?;
    Ok(())
}

/// Takes the words of the record `id`, which is held, out.
pub(super) fn take_out(tx: &Transaction<'_>, id: &str) -> rusqlite::Result<()> {
    count_one_gone(tx)?;
    tx.prepare_cached("DELETE FROM words WHERE rowid = (SELECT n FROM record WHERE id = ?1)")?.execute([id])?;
    Ok(())
}

fn count_one_gone(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.prepare_cached("UPDATE words_drift SET rows_gone = rows_gone + 1")?.execute([])?;
    Ok(())
}

/// Whether more rows were rewritten or taken out since the words were last filled than `allowed`,
/// a share of the records held, and no fewer than [`LEAST_DRIFT`].
pub(super) fn have_drifted(conn: &Connection, allowed: f64) -> rusqlite::Result<bool> {
    let (gone, held): (f64, f64) = conn.query_row(
        "SELECT CAST(rows_gone AS REAL), CAST((SELECT count(*) FROM record) AS REAL) FROM words_drift",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    Ok(gone >= f64::from(LEAST_DRIFT) && gone > allowed * held)
}

/// Empties the full-text index and fills it from `texts`, which has the text of every record that
/// is held, by its id.
///
/// # Panics
///
/// Where a record that is held has no text there. A sweep that fills the words again leaves none so: what it did not
/// meet it takes out before, what it was handed has its text, and where it met a record that could not be read it does
/// not fill them.
pub(super) fn fill_again(tx: &Transaction<'_>, texts: &HashMap<String, Searched>) -> rusqlite::Result<()> {
    tx.execute("INSERT INTO words (words) VALUES ('delete-all')", [])?;
    // In the rising order of the rows: FTS5 writes out what it has gathered in memory each time a row's number is
    // lower than the one before it, so in another order it would do that for about every other record.
    let mut held = tx.prepare("SELECT n, id FROM record ORDER BY n")?;
    let mut write = tx.prepare("INSERT INTO words (rowid, title, body) VALUES (?1, ?2, ?3)")?;
    let mut rows = held.query([])?;
    while let Some(row) = rows.next()? {
        let n: i64 = row.get(0)?;
        let searched = texts
            .get(row.get_ref(1)?.as_str()?)
            .expect("a sweep that fills the words again has the text of every record that is held");
        write.execute(params![n, searched.title, searched.body])?;
    }
    tx.execute("UPDATE words_drift SET rows_gone = 0", [])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::keeping::search_index::handed_in::record::{RecordFields, VersionedRecord};
    use crate::keeping::search_index::handed_in::sweep::{Swept, DRIFT_ALLOWED, LEAST_DRIFT};
    use crate::keeping::search_index::handed_in::Handed;
    use crate::keeping::search_index::made_up::{self, Scratch, Tested};

    /// What the full-text index scores each record that holds "count" or "lanterns", the best first.
    fn scored(scratch: &Scratch) -> rusqlite::Result<Vec<(String, f64)>> {
        scratch
            .conn
            .prepare(
                "SELECT record.id, bm25(words, 4.0, 1.0) FROM words JOIN record ON record.n = words.rowid
                 WHERE words MATCH 'count OR lanterns' ORDER BY 2, 1",
            )?
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect()
    }

    fn rows_gone(scratch: &Scratch) -> rusqlite::Result<i64> {
        scratch.conn.query_row("SELECT rows_gone FROM words_drift", [], |row| row.get(0))
    }

    /// Fourteen tasks: one holds a rare word in its body, and six hold a word that nearly half of
    /// them hold in their titles.
    fn fourteen_tasks() -> Vec<(String, &'static str, &'static str)> {
        let mut tasks = vec![("rare-word".to_owned(), "Trim wicks", "the lanterns")];
        tasks.extend((0..6).map(|n| (format!("common-word-{n}"), "Count crates", "at dusk")));
        tasks.extend((0..7).map(|n| (format!("no-word-{n}"), "Mend sails", "at dawn")));
        tasks
    }

    fn task<'a>(id: &'a str, title: &'a str, what: &'a str, version: &'a [u8]) -> VersionedRecord<'a> {
        let fields = RecordFields::Task { title, what, why: "", done_when: "", labels: &[] };
        VersionedRecord { version, fields, ..made_up::task(id, "") }
    }

    #[test]
    fn records_edited_many_times_are_ranked_as_in_a_fresh_file_once_a_sweep_has_ended() -> Tested {
        let tasks = fourteen_tasks();
        let mut fresh = made_up::search_index()?;
        let mut edited = made_up::search_index()?;
        for (id, title, what) in &tasks {
            fresh.hand_in(&task(id, title, what, b"last"))?;
            edited.hand_in(&task(id, title, what, b"last"))?;
        }
        let as_fresh = scored(&fresh)?;
        assert_eq!(as_fresh[0].0, "rare-word");
        for n in 0..500_u32 {
            edited.hand_in(&task(
                "no-word-0",
                "Mend sails",
                if n % 2 == 0 { "at noon" } else { "at dawn" },
                &n.to_le_bytes(),
            ))?;
        }
        edited.hand_in(&made_up::task("no-word-taken-out", "Mend nets"))?;
        assert_eq!(scored(&edited)?[0].0, "common-word-0", "the edits of one record turned the others round");

        let mut sweep = edited.sweep(DRIFT_ALLOWED)?;
        for (id, title, what) in &tasks {
            sweep.hand_in(&task(id, title, what, b"last"))?;
        }
        assert_eq!(sweep.end()?, Swept { records: 1, relations: 0 });
        assert_eq!(scored(&edited)?, as_fresh, "the order and the scores");
        assert_eq!(rows_gone(&edited)?, 0);
        Ok(())
    }

    /// A segment is what FTS5 writes out at once. Filled in the order of the rows, the few words of these records are
    /// written once, as the sweep's transaction ends.
    #[test]
    fn the_words_are_filled_again_in_the_order_of_their_rows() -> Tested {
        let ids: Vec<String> = (0..50).map(|n| format!("task-{n}")).collect();
        let mut scratch = made_up::search_index()?;
        for id in &ids {
            scratch.hand_in(&made_up::task(id, "Count the lanterns"))?;
        }
        made_up::rewrite(&mut scratch, "task-0", LEAST_DRIFT)?;

        let mut sweep = scratch.sweep(0.0)?;
        for id in &ids {
            sweep.hand_in(&made_up::task(id, "Count the lanterns"))?;
        }
        sweep.end()?;
        assert_eq!(rows_gone(&scratch)?, 0, "the words were filled again");
        let segments: i64 =
            scratch.conn.query_row("SELECT count(DISTINCT segid) FROM words_idx", [], |row| row.get(0))?;
        assert_eq!(segments, 1);
        Ok(())
    }

    #[test]
    fn a_sweep_fills_the_words_again_only_past_the_share_it_is_given() -> Tested {
        let tasks = fourteen_tasks();
        let mut scratch = made_up::search_index()?;
        for (id, title, what) in &tasks {
            scratch.hand_in(&task(id, title, what, b"1"))?;
        }
        assert_eq!(rows_gone(&scratch)?, 0, "a record that is new takes no other's row");
        made_up::rewrite(&mut scratch, "no-word-0", LEAST_DRIFT - 1)?;
        scratch.hand_in(&task("no-word-0", "Mend sails", "at dawn", b"2"))?;
        scratch.hand_in(&task("no-word-0", "Mend sails", "at dawn", b"3"))?;
        assert_eq!(rows_gone(&scratch)?, 20, "a new version with the same text rewrites no words");

        for (allowed, left) in [(20.0 / 14.0, 20), (19.9 / 14.0, 0)] {
            let mut sweep = scratch.sweep(allowed)?;
            for (id, title, what) in &tasks {
                sweep.hand_in(&task(id, title, what, b"3"))?;
            }
            sweep.end()?;
            assert_eq!(rows_gone(&scratch)?, left, "{allowed} allowed");
        }
        Ok(())
    }

    #[test]
    fn words_have_drifted_only_once_a_least_count_of_rows_is_gone_however_few_records_there_are() -> Tested {
        let mut scratch = made_up::search_index()?;
        scratch.hand_in(&made_up::task("task-a", "Count the lanterns"))?;
        made_up::rewrite(&mut scratch, "task-a", 19)?;
        assert!(!scratch.words_have_drifted(DRIFT_ALLOWED)?);
        made_up::rewrite(&mut scratch, "task-a", 1)?;
        assert!(scratch.words_have_drifted(DRIFT_ALLOWED)?);
        Ok(())
    }

    #[test]
    fn a_record_taken_out_counts_as_a_row_gone() -> Tested {
        let mut scratch = made_up::search_index()?;
        let comment = made_up::comment("comment-a", "Seven were dark");
        scratch.hand_in(&comment)?;
        scratch.hand_in(&made_up::deleted(comment))?;
        assert_eq!(rows_gone(&scratch)?, 1);
        Ok(())
    }

    #[test]
    fn a_sweep_that_was_refused_a_record_leaves_the_words_for_the_next_to_fill() -> Tested {
        let mut scratch = made_up::search_index()?;
        scratch.hand_in(&made_up::task("task-a", "Count the lanterns"))?;
        scratch.hand_in(&made_up::task("task-b", "Count the nets"))?;
        made_up::rewrite(&mut scratch, "task-b", LEAST_DRIFT)?;
        scratch.conn.execute_batch(
            "CREATE TRIGGER refuses BEFORE UPDATE ON record WHEN new.id = 'task-a'
             BEGIN SELECT RAISE(ABORT, 'refused by a test'); END",
        )?;

        let edited = |id, title| VersionedRecord { version: b"2", ..made_up::task(id, title) };
        let mut sweep = scratch.sweep(0.0)?;
        assert_eq!(sweep.hand_in(&edited("task-b", "Count the sails"))?, Handed::Written);
        assert!(sweep.hand_in(&edited("task-a", "Count the lamps")).is_err());
        sweep.end()?;
        assert_eq!(made_up::holding(&scratch, "lanterns")?, ["task-a"], "it is held with the words it had");
        assert_eq!(made_up::holding(&scratch, "sails")?, ["task-b"]);
        Ok(())
    }

    #[test]
    fn a_sweep_that_could_not_read_a_record_leaves_its_words_and_the_drift_until_one_has_read_everything() -> Tested {
        let mut scratch = made_up::search_index()?;
        let unread = made_up::task("task-unread", "Count the lanterns");
        let edited = VersionedRecord { version: b"2", ..made_up::task("task-edited", "Count the sails") };
        scratch.hand_in(&unread)?;
        scratch.hand_in(&edited)?;
        made_up::rewrite(&mut scratch, "task-edited", LEAST_DRIFT)?;

        let mut sweep = scratch.sweep(0.0)?;
        sweep.hand_in(&edited)?;
        sweep.could_not_be_read("task-unread");
        sweep.end()?;
        assert_eq!(made_up::holding(&scratch, "lanterns")?, ["task-unread"]);
        assert_eq!(made_up::holding(&scratch, "sails")?, ["task-edited"]);
        assert_eq!(rows_gone(&scratch)?, 21, "with the one that the sweep wrote");

        let mut sweep = scratch.sweep(0.0)?;
        sweep.hand_in(&unread)?;
        sweep.hand_in(&edited)?;
        // As when it was changed meanwhile and could not be read again: its text is known.
        sweep.could_not_be_read("task-unread");
        sweep.end()?;
        assert_eq!(made_up::holding(&scratch, "lanterns")?, ["task-unread"]);
        assert_eq!(rows_gone(&scratch)?, 0);
        Ok(())
    }
}
