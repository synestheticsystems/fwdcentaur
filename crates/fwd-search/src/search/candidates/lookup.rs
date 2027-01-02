//! Looking a record up by its address, which is no search: a decision by its number, any record by
//! the start of its id, the one it has or one it had before (`lookup/former_ids.rs`).

mod former_ids;

use super::query::{Address, Query};
use crate::{SearchReach, SearchedKind};
use rusqlite::{params, Connection, OptionalExtension};

/// The decision with a number in a project. `?1` is the project, `?2` the number.
const DECISION_NUMBERED: &str = "SELECT id FROM record WHERE project = ?1 AND number = ?2 ORDER BY id";

/// The record whose id starts with `?1`, and none when more than one does. `?2` is the one project
/// in reach or null for every project. No character of an id sorts after `z`, so the ids that
/// start with a word are those from the word up to the word and `{`, the character after `z`.
const STARTING_WITH: &str = "
    SELECT min(id) FROM record
    WHERE id >= ?1 AND id < ?1 || '{' AND (?2 IS NULL OR project = ?2)
    HAVING count(*) = 1";

/// A record that a query names by its address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LookedUp {
    /// The record's id.
    pub record: String,
    pub named_by: NamedBy,
}

/// The kind of address by which a query names a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NamedBy {
    /// A decision's number.
    Number,
    /// Its id, or the start of it, or that of an id it had before.
    Id,
}

impl Address<'_> {
    pub(super) fn named_by(&self) -> NamedBy {
        match self {
            Address::DecisionNumbered(_) => NamedBy::Number,
            Address::StartOfAnId(_) => NamedBy::Id,
        }
    }
}

/// What `query` names by an address, in the query's order: `D<number>`, the decision of that number in
/// the project the search is asked from; and a word long enough to be the start of an id
/// (`fwd_core::ops::may_start_an_id`) that starts exactly one record's id in reach. Where it starts no id that
/// a record has now, `formerly` says which record had such an id before. Each record is given by its id with the
/// address, and one that is named twice is there twice. They are of whatever kind: the kinds a caller asks for
/// narrow a search, and a lookup is none.
pub(super) fn looked_up<'a>(
    conn: &Connection,
    query: &Query<'a>,
    formerly: &[(&str, &str)],
    reach: SearchReach<'_>,
) -> rusqlite::Result<Vec<(Address<'a>, String)>> {
    let mut numbered = conn.prepare_cached(DECISION_NUMBERED)?;
    let mut starting_with = conn.prepare_cached(STARTING_WITH)?;
    let mut looked_up = Vec::new();
    for address in query.addresses() {
        let found: Vec<String> = match address {
            Address::DecisionNumbered(number) => numbered
                .query_map(params![reach.asked_from(), number], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?,
            Address::StartOfAnId(start) => {
                let present =
                    starting_with.query_row(params![start, reach.only_project()], |row| row.get(0)).optional()?;
                match present {
                    Some(record) => vec![record],
                    None => former_ids::once_called(conn, start, formerly, reach)?.into_iter().collect(),
                }
            }
        };
        looked_up.extend(found.into_iter().map(|record| (address, record)));
    }
    Ok(looked_up)
}

/// Whether one of the records that were `looked_up` is of `kinds`. Each is held, by the state of the file in which
/// it was looked up.
pub(super) fn one_is_of(conn: &Connection, looked_up: &[LookedUp], kinds: &[SearchedKind]) -> rusqlite::Result<bool> {
    let mut kind_of = conn.prepare_cached("SELECT kind FROM record WHERE id = ?1")?;
    for LookedUp { record, .. } in looked_up {
        let kind: String = kind_of.query_row([record], |row| row.get(0))?;
        if kinds.iter().any(|asked_for| asked_for.word() == kind) {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keeping::search_index::handed_in::record::VersionedRecord;
    use crate::keeping::search_index::made_up::{self, Tested, PROJECT};
    use crate::search::candidates::FoundByWords;
    use fwd_core::search_contract::bounds::CandidateBounds;

    const NONE: [&str; 0] = [];

    /// The ids of the records that were looked up.
    fn ids(found: &FoundByWords) -> Vec<&str> {
        found.looked_up.iter().map(|up| up.record.as_str()).collect()
    }

    #[test]
    fn no_lookup_reads_a_whole_table_or_every_record_of_a_project() -> Tested {
        let scratch = made_up::search_index()?;
        made_up::assert_read_by_index(&scratch, DECISION_NUMBERED, &[], &["record_decision_number"])?;
        made_up::assert_read_by_index(&scratch, STARTING_WITH, &[], &["sqlite_autoindex_record_1"])?;
        Ok(())
    }

    #[test]
    fn a_decisions_number_among_the_words_is_looked_up_and_stands_first() -> Tested {
        let mut scratch = made_up::search_index()?;
        scratch.hand_in(&made_up::decision("decision-7", 7, "Sails are mended"))?;
        let elsewhere = VersionedRecord { project: "project-b", ..made_up::decision("decision-7-b", 7, "Ropes") };
        scratch.hand_in(&elsewhere)?;
        scratch.hand_in(&made_up::task("task-a", "Lanterns, lanterns: what of the lanterns"))?;
        // As many without the number, so that it is not common and the search asks for it too.
        for id in ["task-b", "task-c"] {
            scratch.hand_in(&made_up::task(id, "Coil ropes"))?;
        }

        let here = CandidateBounds::of(SearchReach::of(PROJECT));
        for query in ["what of the lanterns, by D7?", "lanterns (d7)", "D7 lanterns D7", "D7-based lanterns"] {
            let found = scratch.candidates_by_words(query, &[], here)?;
            assert_eq!(ids(&found), ["decision-7"], "{query}");
            let ranked: Vec<(&str, u32)> = found.candidates.iter().map(|c| (c.record.as_str(), c.rank)).collect();
            assert_eq!(ranked, [("task-a", 1)], "it is not brought forward beside its lookup, and takes no rank");
        }

        let widened = CandidateBounds { reach: here.reach.widened(), ..here };
        let found = scratch.candidates_by_words("lanterns D7", &[], widened)?;
        assert_eq!(ids(&found), ["decision-7"], "a number is one of the project the search is asked from");
        assert_eq!(ids(&scratch.candidates_by_words("\"D7\"", &[], here)?), NONE, "a phrase is no address");
        assert_eq!(ids(&scratch.candidates_by_words("D8", &[], here)?), NONE);
        Ok(())
    }

    #[test]
    fn the_start_of_an_id_among_the_words_is_looked_up_and_stands_first() -> Tested {
        let mut scratch = made_up::search_index()?;
        let id = "aZ-9_bQ7xK3aLm2Pq8Rt5Vw1Yc4Df6Gh0Jk3Nn7Ss2U";
        scratch.hand_in(&made_up::task(id, "Mend the sails"))?;
        scratch.hand_in(&made_up::task("task-a", "Count the lanterns"))?;
        let elsewhere = VersionedRecord { project: "project-b", ..made_up::task("zz9_far-away", "Count the ropes") };
        scratch.hand_in(&elsewhere)?;

        let here = CandidateBounds::of(SearchReach::of(PROJECT));
        for query in ["lanterns aZ-9_b", "lanterns of [[aZ-9_bQ7]]?", &format!("aZ-9_b lanterns {id}")] {
            let found = scratch.candidates_by_words(query, &[], here)?;
            assert_eq!(ids(&found), [id], "{query}: once, however often it is named");
            assert_eq!(found.candidates.iter().map(|c| c.record.as_str()).collect::<Vec<_>>(), ["task-a"], "{query}");
        }
        for no_address in ["aZ-9_", "AZ-9_B", "aZ-9_bX", &format!("{id}0")] {
            assert_eq!(ids(&scratch.candidates_by_words(no_address, &[], here)?), NONE, "{no_address}");
        }
        assert_eq!(ids(&scratch.candidates_by_words("zz9_far", &[], here)?), NONE, "it is out of reach");
        let widened = CandidateBounds { reach: here.reach.widened(), ..here };
        assert_eq!(ids(&scratch.candidates_by_words("zz9_far", &[], widened)?), ["zz9_far-away"]);
        Ok(())
    }

    #[test]
    fn a_full_id_brings_forward_the_texts_that_name_it_and_not_those_that_hold_a_piece_of_it() -> Tested {
        let mut scratch = made_up::search_index()?;
        let id = "D7-9_bQ7xK3aLm2Pq8Rt5Vw1Yc4Df6Gh0Jk3Nn7Ss2U";
        scratch.hand_in(&made_up::task(id, "Mend the sails"))?;
        scratch.hand_in(&made_up::decision("decision-7", 7, "Lanterns are counted at dusk"))?;
        scratch.hand_in(&made_up::task("task-nine", "Count 9 lanterns"))?;
        let names_it = format!("Waits on [[{id}]]");
        scratch.hand_in(&made_up::comment("comment-a", &names_it))?;

        let found = scratch.candidates_by_words(id, &[], CandidateBounds::of(SearchReach::of(PROJECT)))?;
        assert_eq!(ids(&found), [id], "and not the decision whose number it begins with");
        let candidates: Vec<&str> = found.candidates.iter().map(|c| c.record.as_str()).collect();
        assert_eq!(candidates, ["comment-a"]);
        assert_eq!(made_up::ties_of(&scratch, "comment-a")?, [], "the text names no decision");
        Ok(())
    }

    #[test]
    fn the_start_of_an_id_that_is_looked_up_is_asked_whole_and_one_that_is_not_as_its_words() -> Tested {
        let mut scratch = made_up::search_index()?;
        let id = "aZ-9_bQ7xK3aLm2Pq8Rt5Vw1Yc4Df6Gh0Jk3Nn7Ss2U";
        scratch.hand_in(&made_up::task(id, "Mend the sails"))?;
        scratch.hand_in(&made_up::task("task-nine", "Count 9 lanterns"))?;
        scratch.hand_in(&made_up::comment("comment-a", "Waits on aZ-9_bQ7"))?;
        // Enough without the 9, so that it is not common.
        for id in ["task-ropes", "task-crates"] {
            scratch.hand_in(&made_up::task(id, "Coil ropes"))?;
        }
        let here = CandidateBounds::of(SearchReach::of(PROJECT));
        let candidates = |query: &str| -> Result<Vec<String>, crate::SearchIndexError> {
            let mut found: Vec<String> =
                scratch.candidates_by_words(query, &[], here)?.candidates.into_iter().map(|c| c.record).collect();
            found.sort();
            Ok(found)
        };
        assert_eq!(candidates("aZ-9_bQ7")?, ["comment-a"], "the texts that hold it, and not those with a piece of it");
        assert_eq!(candidates("aZ-9_bQ8")?, ["comment-a", "task-nine"], "no id starts with it, so it is words");
        Ok(())
    }

    #[test]
    fn a_word_that_starts_two_ids_is_no_lookup() -> Tested {
        let mut scratch = made_up::search_index()?;
        scratch.hand_in(&made_up::task("aZ9bQ7-one", "Mend the sails"))?;
        scratch.hand_in(&made_up::task("aZ9bQ7-two", "Count the lanterns"))?;
        let here = CandidateBounds::of(SearchReach::of(PROJECT));
        assert_eq!(ids(&scratch.candidates_by_words("aZ9bQ7", &[], here)?), NONE);
        assert_eq!(ids(&scratch.candidates_by_words("aZ9bQ7-t", &[], here)?), ["aZ9bQ7-two"]);
        Ok(())
    }

    #[test]
    fn a_lookup_answers_whatever_kinds_are_asked_for() -> Tested {
        let mut scratch = made_up::search_index()?;
        scratch.hand_in(&made_up::decision("decision-7", 7, "Lanterns are counted at dusk"))?;
        scratch.hand_in(&made_up::task("aZ9bQ7-one", "Count the lanterns"))?;
        let comments =
            CandidateBounds { kinds: &[SearchedKind::Comment], ..CandidateBounds::of(SearchReach::of(PROJECT)) };
        let found = scratch.candidates_by_words("lanterns aZ9bQ7 D7", &[], comments)?;
        assert_eq!(ids(&found), ["aZ9bQ7-one", "decision-7"], "in the order the query names them");
        assert_eq!(found.candidates, []);
        Ok(())
    }

    #[test]
    fn a_record_that_is_looked_up_comes_with_the_address_that_named_it_first() -> Tested {
        let mut scratch = made_up::search_index()?;
        scratch.hand_in(&made_up::decision("hereD012", 12, "Lanterns are counted at dusk"))?;
        let here = CandidateBounds::of(SearchReach::of(PROJECT));
        for (query, named_by) in [
            ("D12", NamedBy::Number),
            ("hereD012", NamedBy::Id),
            ("hereD012 \"D12\"", NamedBy::Id),
            ("hereD012 D12", NamedBy::Id),
            ("D12 hereD0", NamedBy::Number),
        ] {
            let found = scratch.candidates_by_words(query, &[], here)?;
            assert_eq!(found.looked_up, [LookedUp { record: "hereD012".into(), named_by }], "{query}");
        }
        Ok(())
    }
}
