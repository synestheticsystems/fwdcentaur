//! Which record had an id before that a word of a query starts.
//!
//! When a store gives its records new ids, the texts that were written before still hold the old ones, and
//! people still search by them. This crate does not read the store, so whoever searches looks the former ids up
//! there and hands in what it found. Whether an id of now starts with the word is seen here, by the file.

use crate::SearchReach;
use rusqlite::{params, Connection, OptionalExtension};

/// The record `?1`, when it is held and in reach, and when `?2` starts no id that a record has now, in
/// whatever project. `?3` is the one project in reach or null for every project. The ids that start with a word
/// are found as by [`STARTING_WITH`](super::STARTING_WITH).
const ONCE_CALLED: &str = "
    SELECT id FROM record
    WHERE id = ?1 AND (?3 IS NULL OR project = ?3)
      AND NOT EXISTS (SELECT 1 FROM record WHERE id >= ?2 AND id < ?2 || '{')";

/// The record that `formerly` has for `start`, the start of an id it had before. None while any id of now starts
/// so, be it out of reach or one of several: the word then means that one.
pub(super) fn once_called(
    conn: &Connection,
    start: &str,
    formerly: &[(&str, &str)],
    reach: SearchReach<'_>,
) -> rusqlite::Result<Option<String>> {
    let Some((_, record)) = formerly.iter().find(|(former, _)| *former == start) else { return Ok(None) };
    conn.prepare_cached(ONCE_CALLED)?
        .query_row(params![record, start, reach.only_project()], |row| row.get(0))
        .optional()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keeping::search_index::handed_in::record::VersionedRecord;
    use crate::keeping::search_index::made_up::{self, Scratch, Tested, PROJECT};
    use crate::search::candidates::{FoundByWords, LookedUp, NamedBy};
    use crate::SearchedKind;
    use fwd_core::search_contract::bounds::CandidateBounds;

    fn here() -> CandidateBounds<'static> {
        CandidateBounds::of(SearchReach::of(PROJECT))
    }

    fn everywhere() -> CandidateBounds<'static> {
        CandidateBounds { reach: here().reach.widened(), ..here() }
    }

    fn by_id(record: &str) -> LookedUp {
        LookedUp { record: record.to_owned(), named_by: NamedBy::Id }
    }

    /// The task `task-new`, whose id was `aZ-9_bQ7-old` once, a comment that holds that id and one with a piece
    /// of it, and enough without the piece that it is not common.
    fn renamed() -> Result<Scratch, Box<dyn std::error::Error>> {
        let mut scratch = made_up::search_index()?;
        scratch.hand_in(&made_up::task("task-new", "Mend the sails"))?;
        scratch.hand_in(&made_up::comment("comment-a", "Waits on aZ-9_bQ7-old"))?;
        scratch.hand_in(&made_up::task("task-nine", "Count 9 lanterns"))?;
        for id in ["task-ropes", "task-crates"] {
            scratch.hand_in(&made_up::task(id, "Coil ropes"))?;
        }
        Ok(scratch)
    }

    fn candidates(found: &FoundByWords) -> Vec<&str> {
        let mut candidates: Vec<&str> = found.candidates.iter().map(|found| found.record.as_str()).collect();
        candidates.sort();
        candidates
    }

    #[test]
    fn the_lookup_of_a_former_id_reads_no_whole_table() -> Tested {
        let scratch = made_up::search_index()?;
        made_up::assert_read_by_index(&scratch, ONCE_CALLED, &[], &["sqlite_autoindex_record_1"])?;
        Ok(())
    }

    #[test]
    fn a_former_id_is_looked_up_and_brings_forward_the_texts_that_hold_it_and_not_those_with_a_piece_of_it() -> Tested {
        let mut scratch = renamed()?;
        let formerly = [("aZ-9_bQ7", "task-new")];
        let found = scratch.candidates_by_words("aZ-9_bQ7", &formerly, here())?;
        assert_eq!(found.looked_up, [by_id("task-new")]);
        assert_eq!(candidates(&found), ["comment-a"]);

        let unknown = scratch.candidates_by_words("aZ-9_bQ7", &[], here())?;
        assert_eq!(unknown.looked_up, []);
        assert_eq!(candidates(&unknown), ["comment-a", "task-nine"], "as no former id that is known, it is words");

        // Among others it stands where the query names it, whatever kinds are asked for.
        scratch.hand_in(&made_up::decision("decision-7", 7, "Ropes are coiled"))?;
        let comments = CandidateBounds { kinds: &[SearchedKind::Comment], ..here() };
        let found = scratch.candidates_by_words("task-nine aZ-9_bQ7 D7 task-new", &formerly, comments)?;
        let named: Vec<&str> = found.looked_up.iter().map(|up| up.record.as_str()).collect();
        assert_eq!(named, ["task-nine", "task-new", "decision-7"], "once, though its present id is there too");
        Ok(())
    }

    #[test]
    fn a_present_id_wins_over_a_former_one_and_so_do_two_and_one_that_is_out_of_reach() -> Tested {
        let mut scratch = renamed()?;
        let formerly = [("aZ-9_bQ7", "task-new")];
        let looked_up = |scratch: &Scratch, bounds| {
            scratch.candidates_by_words("aZ-9_bQ7", &formerly, bounds).map(|found| found.looked_up)
        };
        let elsewhere = VersionedRecord { project: "project-b", ..made_up::task("aZ-9_bQ7-b", "Trim") };
        scratch.hand_in(&elsewhere)?;
        assert_eq!(looked_up(&scratch, here())?, [], "it is out of reach, and the word means it all the same");
        assert_eq!(looked_up(&scratch, everywhere())?, [by_id("aZ-9_bQ7-b")]);

        scratch.hand_in(&made_up::task("aZ-9_bQ7-a", "Trim"))?;
        assert_eq!(looked_up(&scratch, here())?, [by_id("aZ-9_bQ7-a")]);
        assert_eq!(looked_up(&scratch, everywhere())?, [], "two start so");
        Ok(())
    }

    #[test]
    fn a_former_id_of_a_record_that_is_out_of_reach_or_not_held_names_nothing() -> Tested {
        let mut scratch = renamed()?;
        let elsewhere = VersionedRecord { project: "project-b", ..made_up::task("task-elsewhere", "Trim") };
        scratch.hand_in(&elsewhere)?;
        let looked_up = |record, bounds| {
            scratch.candidates_by_words("aZ-9_bQ7", &[("aZ-9_bQ7", record)], bounds).map(|found| found.looked_up)
        };
        assert_eq!(looked_up("task-elsewhere", here())?, []);
        assert_eq!(looked_up("task-elsewhere", everywhere())?, [by_id("task-elsewhere")]);
        assert_eq!(looked_up("task-not-held", everywhere())?, []);
        Ok(())
    }
}
