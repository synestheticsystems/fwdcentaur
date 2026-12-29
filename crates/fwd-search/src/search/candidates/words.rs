//! What a query's words bring forward: the records that hold them, by the full-text index.

use super::lookup::{self, LookedUp};
use super::query::{Address, Query};
use crate::{SearchIndex, SearchIndexError, SearchedKind};
use fwd_core::search_contract::bounds::{Candidate, CandidateBounds};
use rusqlite::{params, Connection};
use std::collections::HashSet;

/// What the words of a query find. What is looked up stands first, before every candidate, and
/// is not among them, so that it takes no rank from one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundByWords {
    /// The records the query names by their address, in the query's order. One that it names in two ways
    /// is there by the first.
    pub looked_up: Vec<LookedUp>,
    /// The records that hold its words, the best first.
    pub candidates: Vec<Candidate>,
    /// The words that were asked, in the full-text index's own language, and none for a query without one.
    pub(crate) words_asked: Option<String>,
}

/// The records of `kinds` that hold a word of the query, the best first: `bm25` scores a record
/// higher for more of the words and for rarer ones, a word of the title counting four times one of
/// the body. `?1` is the query, `?2` the one project in reach or null for every project, `?3`
/// how many. Records that score alike stand in the order of their ids, so that one query has
/// one answer.
fn holding_the_words(kinds: &[SearchedKind]) -> String {
    let kinds: Vec<String> = kinds.iter().map(|kind| format!("'{}'", kind.word())).collect();
    format!(
        "SELECT record.id FROM words CROSS JOIN record ON record.n = words.rowid
         WHERE words MATCH ?1 AND (?2 IS NULL OR record.project = ?2) AND record.kind IN ({})
         ORDER BY bm25(words, 4.0, 1.0), record.id
         LIMIT ?3",
        kinds.join(", ")
    )
}

/// Whether more records than `half` of them all hold `word`. The full-text index weighs such a word
/// at next to nothing while its count of rows is right, so asking it would score most of the
/// records there are and move none.
fn is_common(conn: &Connection, word: &str, half: i64) -> rusqlite::Result<bool> {
    conn.prepare_cached("SELECT 1 FROM words WHERE words MATCH ?1 LIMIT 1 OFFSET ?2")?.exists(params![word, half])
}

impl SearchIndex {
    /// Finds records by the words of `query`, which are alternatives: a record is brought
    /// forward for any of them. A word that more than half of the records of every project hold
    /// brings none forward by itself, unless the query is of such words alone. A part between
    /// double quotes is one alternative, and brings forward the records that hold it as a phrase.
    /// Nothing in a query is read as syntax.
    ///
    /// `formerly` pairs a word of the query that starts an id which a record had before, one of
    /// [`starts_of_ids`](super::starts_of_ids), with the id that the record has now. The record is looked up by
    /// the former id as by its present one, and the texts that hold the former one are found.
    pub fn candidates_by_words(
        &self,
        query: &str,
        formerly: &[(&str, &str)],
        bounds: CandidateBounds<'_>,
    ) -> Result<FoundByWords, SearchIndexError> {
        let query = Query::of(query);
        self.reading(|conn| {
            let (mut looked_up, mut starts_that_name) = (Vec::<LookedUp>::new(), Vec::new());
            for (address, record) in lookup::looked_up(conn, &query, formerly, bounds.reach)? {
                if let Address::StartOfAnId(start) = address {
                    starts_that_name.push(start);
                }
                if !looked_up.iter().any(|up| up.record == record) {
                    looked_up.push(LookedUp { record, named_by: address.named_by() });
                }
            }
            // As many more are asked for as were looked up, so that leaving those out leaves the
            // list whole.
            let asked_for = i64::from(bounds.at_most) + looked_up.len() as i64;
            let words_asked = alternatives(conn, &query, &starts_that_name)?;
            let holding = match &words_asked {
                Some(words_asked) => holding_one_of(conn, words_asked, bounds, asked_for)?,
                None => Vec::new(),
            };
            let candidates = (1..=bounds.at_most)
                .zip(holding.into_iter().filter(|record| !looked_up.iter().any(|up| up.record == *record)))
                .map(|(rank, record)| Candidate { record, rank })
                .collect();
            Ok(FoundByWords { looked_up, candidates, words_asked })
        })
    }

    /// Which of `records` hold one of `words_asked`, however far down the list of candidates they would
    /// stand.
    pub(crate) fn which_hold_one_of(
        &self,
        words_asked: &str,
        records: &[&str],
    ) -> Result<HashSet<String>, SearchIndexError> {
        self.reading(|conn| {
            let mut holding = HashSet::new();
            let mut holds = conn.prepare_cached(
                "SELECT 1 FROM words WHERE words MATCH ?1 AND rowid = (SELECT n FROM record WHERE id = ?2)",
            )?;
            for record in records {
                if holds.exists([words_asked, record])? {
                    holding.insert(record.to_string());
                }
            }
            Ok(holding)
        })
    }
}

/// `query` in the full-text index's own language, less the words that are common here. `starts_that_name`
/// are the starts of ids by which it names a record.
fn alternatives(conn: &Connection, query: &Query<'_>, starts_that_name: &[&str]) -> rusqlite::Result<Option<String>> {
    // Counted for the first word that is asked about, and for a query of phrases not at all.
    let mut half = None;
    let is_common = |word: &str| {
        let half = match half {
            Some(half) => half,
            None => *half.insert(conn.query_row("SELECT count(*) FROM record", [], |row| row.get::<_, i64>(0))? / 2),
        };
        is_common(conn, word, half)
    };
    query.as_alternatives(starts_that_name, is_common)
}

/// The records within `bounds` that hold one of `words_asked`, the best first, `asked_for` of them at
/// the most.
fn holding_one_of(
    conn: &Connection,
    words_asked: &str,
    bounds: CandidateBounds<'_>,
    asked_for: i64,
) -> rusqlite::Result<Vec<String>> {
    conn.prepare_cached(&holding_the_words(bounds.kinds))?
        .query_map(params![words_asked, bounds.reach.only_project(), asked_for], |row| row.get(0))?
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search_index::handed_in::record::{RecordFields, VersionedRecord};
    use crate::search_index::made_up::{self, Scratch, Tested, PROJECT};
    use crate::SearchReach;

    const NONE: [&str; 0] = [];

    fn here() -> CandidateBounds<'static> {
        CandidateBounds::of(SearchReach::of(PROJECT))
    }

    /// The records the words of `query` bring forward, the best first.
    fn found(scratch: &Scratch, query: &str, bounds: CandidateBounds<'_>) -> Result<Vec<String>, SearchIndexError> {
        let candidates = scratch.candidates_by_words(query, &[], bounds)?.candidates;
        assert!(candidates.iter().zip(1..).all(|(candidate, rank)| candidate.rank == rank), "{candidates:?}");
        Ok(candidates.into_iter().map(|candidate| candidate.record).collect())
    }

    /// A task with a title and a what.
    fn task<'a>(id: &'a str, title: &'a str, what: &'a str) -> VersionedRecord<'a> {
        let fields = RecordFields::Task { title, what, why: "", done_when: "", labels: &[] };
        VersionedRecord { fields, ..made_up::task(id, "") }
    }

    #[test]
    fn a_record_with_more_and_rarer_words_of_the_query_is_brought_forward_first() -> Tested {
        let mut scratch = made_up::search_index()?;
        for (id, title) in [
            ("a-common-word", "Count the crates"),
            ("b-common-word", "Count the ropes"),
            ("c-common-word", "Count the sails"),
            ("d-rare-word", "Paint the lanterns"),
            ("e-both-words", "Count the lanterns"),
            ("f-no-word", "Sweep a quay"),
            ("g-no-word", "Mend a net"),
            ("h-no-word", "Light a fire"),
        ] {
            scratch.hand_in(&made_up::task(id, title))?;
        }
        assert_eq!(
            found(&scratch, "count lanterns", here())?,
            ["e-both-words", "d-rare-word", "a-common-word", "b-common-word", "c-common-word"]
        );
        Ok(())
    }

    #[test]
    fn a_query_is_answered_from_one_state_of_the_file_whatever_is_written_meanwhile() -> Tested {
        let mut scratch = made_up::search_index()?;
        scratch.hand_in(&made_up::decision("decision-7", 7, "Sails are mended"))?;
        scratch.hand_in(&made_up::task("task-a", "Count the lanterns"))?;
        let another = made_up::another_connection(&scratch)?;
        made_up::just_before("bm25", &mut scratch, move || another.execute_batch("DELETE FROM record"));

        let found = scratch.candidates_by_words("lanterns, by D7", &[], here())?;
        made_up::it_happened()?;
        assert_eq!(found.looked_up.len(), 1);
        assert_eq!(found.candidates.len(), 1, "the decision was there, so the task was too");
        assert_eq!(scratch.candidates_by_words("lanterns, by D7", &[], here())?.looked_up, [], "and now neither is");
        Ok(())
    }

    #[test]
    fn a_word_in_a_title_counts_as_four_in_a_body() -> Tested {
        let mut scratch = made_up::search_index()?;
        // Each is as long as the others, so that their number of words weighs nothing.
        scratch.hand_in(&task("a-three-in-the-body", "Sweep", "lanterns lanterns lanterns quay mole"))?;
        scratch.hand_in(&task("b-one-in-the-title", "Lanterns", "sweep quay mole pier dock"))?;
        scratch.hand_in(&task("c-five-in-the-body", "Sweep", "lanterns lanterns lanterns lanterns lanterns"))?;
        assert_eq!(
            found(&scratch, "lanterns", here())?,
            ["c-five-in-the-body", "b-one-in-the-title", "a-three-in-the-body"]
        );
        Ok(())
    }

    #[test]
    fn a_quoted_phrase_brings_forward_only_records_that_hold_the_phrase() -> Tested {
        let mut scratch = made_up::search_index()?;
        scratch.hand_in(&made_up::task("task-phrase", "Count the lanterns on the quay"))?;
        scratch.hand_in(&made_up::task("task-words", "The quay has lanterns to count"))?;
        // As many without the words, so that none of them is common.
        scratch.hand_in(&made_up::task("task-sails", "Mend sails"))?;
        scratch.hand_in(&made_up::task("task-ropes", "Coil ropes"))?;
        assert_eq!(found(&scratch, "\"the lanterns, on the QUAY\"", here())?, ["task-phrase"]);
        assert_eq!(found(&scratch, "the lanterns on the quay", here())?.len(), 2, "without quotes they are words");
        let with_a_word = found(&scratch, "\"lanterns on the quay\" has", here())?;
        assert_eq!(with_a_word.len(), 2, "a phrase is one alternative beside the other words: {with_a_word:?}");
        Ok(())
    }

    #[test]
    fn a_query_full_of_the_full_text_indexs_syntax_is_asked_as_plain_words() -> Tested {
        let mut scratch = made_up::search_index()?;
        scratch.hand_in(&made_up::task("task-lanterns", "Count the lanterns"))?;
        scratch.hand_in(&made_up::task("task-near", "Moor near the quay"))?;
        scratch.hand_in(&made_up::task("task-lantern-oil", "Buy lanternoil"))?;
        for query in [
            "lanterns*",
            "\"lanterns",
            "lanterns\"",
            "(lanterns",
            "lanterns) AND (",
            "-lanterns",
            "body: lanterns",
            "{title body} : lanterns",
            "^lanterns + sails",
            "lanterns AND sails",
            "NOT lanterns",
            "AND OR NOT lanterns",
            "lanterns' OR 1; --\0",
            "\"the\0lanterns\"",
        ] {
            assert_eq!(found(&scratch, query, here())?, ["task-lanterns"], "{query}");
        }
        assert_eq!(found(&scratch, "NEAR(sails ropes, 2)", here())?, ["task-near"], "near is a word like any other");
        for no_word in ["", "*", "\"\"", "( - : )"] {
            assert_eq!(found(&scratch, no_word, here())?, NONE, "{no_word:?}");
        }
        let long: Vec<String> = (0..5_000).map(|n| format!("word{n}")).collect();
        assert_eq!(found(&scratch, &format!("{} lanterns", long.join(" ")), here())?, ["task-lanterns"]);
        Ok(())
    }

    #[test]
    fn a_word_that_most_records_hold_brings_forward_no_record_by_itself() -> Tested {
        let mut scratch = made_up::search_index()?;
        for (id, title) in [
            ("task-crates", "Count the crates"),
            ("task-ropes", "Count the ropes"),
            ("task-both", "Count lanterns"),
            ("task-paint", "Paint lanterns"),
        ] {
            scratch.hand_in(&made_up::task(id, title))?;
        }
        let sorted = |scratch: &Scratch| -> Result<Vec<String>, SearchIndexError> {
            let mut records = found(scratch, "count lanterns", here())?;
            records.sort();
            Ok(records)
        };
        assert_eq!(sorted(&scratch)?, ["task-both", "task-paint"], "three of four count");

        for id in ["sails-a", "sails-b"] {
            scratch.hand_in(&VersionedRecord { project: "project-b", ..made_up::task(id, "Mend sails") })?;
        }
        assert_eq!(
            sorted(&scratch)?,
            ["task-both", "task-crates", "task-paint", "task-ropes"],
            "half of the records of every project is not most of them"
        );
        Ok(())
    }

    #[test]
    fn a_query_of_common_words_alone_still_finds_what_holds_them() -> Tested {
        let mut scratch = made_up::search_index()?;
        for (id, title) in [("task-a", "Count the crates"), ("task-b", "Count the ropes"), ("task-c", "Mend sails")] {
            scratch.hand_in(&made_up::task(id, title))?;
        }
        for query in ["count", "Count the"] {
            assert_eq!(found(&scratch, query, here())?, ["task-a", "task-b"], "{query}");
        }
        Ok(())
    }

    #[test]
    fn another_form_of_a_word_finds_it() -> Tested {
        let mut scratch = made_up::search_index()?;
        scratch.hand_in(&made_up::task("task-a", "Counting the lanterns"))?;
        for form in ["lantern", "LANTERNS", "counted", "count"] {
            assert_eq!(found(&scratch, form, here())?, ["task-a"], "{form}");
        }
        Ok(())
    }

    #[test]
    fn a_word_is_found_whether_its_accents_are_characters_of_their_own_or_not() -> Tested {
        let mut scratch = made_up::search_index()?;
        scratch.hand_in(&made_up::task("task-composed", "Le résumé du phare"))?;
        scratch.hand_in(&made_up::task("task-combining", "Le re\u{301}sume\u{301} du port"))?;
        for id in ["sails-a", "sails-b"] {
            scratch.hand_in(&made_up::task(id, "Mend sails"))?;
        }
        for query in ["résumé", "resume", "re\u{301}sume\u{301}", "\"le re\u{301}sume\u{301} du\""] {
            let mut records = found(&scratch, query, here())?;
            records.sort();
            assert_eq!(records, ["task-combining", "task-composed"], "{query}");
        }
        Ok(())
    }

    #[test]
    fn words_bring_forward_only_records_in_reach_and_of_the_kinds_asked_for() -> Tested {
        let mut scratch = made_up::search_index()?;
        scratch.hand_in(&made_up::task("task-here", "Lanterns"))?;
        scratch.hand_in(&made_up::decision("decision-here", 7, "Lanterns"))?;
        scratch.hand_in(&made_up::comment("comment-here", "Lanterns"))?;
        scratch.hand_in(&VersionedRecord { project: "project-b", ..made_up::task("task-elsewhere", "Lanterns") })?;

        let sorted = |bounds| -> Result<Vec<String>, SearchIndexError> {
            let mut records = found(&scratch, "lanterns", bounds)?;
            records.sort();
            Ok(records)
        };
        assert_eq!(sorted(here())?, ["comment-here", "decision-here", "task-here"]);
        let everywhere = CandidateBounds { reach: here().reach.widened(), ..here() };
        assert_eq!(sorted(everywhere)?, ["comment-here", "decision-here", "task-elsewhere", "task-here"]);
        let tasks_and_comments = &[SearchedKind::Task, SearchedKind::Comment];
        assert_eq!(sorted(CandidateBounds { kinds: tasks_and_comments, ..here() })?, ["comment-here", "task-here"]);
        assert_eq!(sorted(CandidateBounds { kinds: &[SearchedKind::Scope], ..here() })?, NONE);
        Ok(())
    }

    #[test]
    fn words_bring_forward_fifty_at_the_most() -> Tested {
        let mut scratch = made_up::search_index()?;
        // The last of them first, so that the order they stand in is not the one they came in.
        for n in (0..60).rev() {
            scratch.hand_in(&made_up::task(&format!("task-{n:02}"), "Count the lanterns"))?;
            // As many without the word, so that it is not common.
            scratch.hand_in(&made_up::task(&format!("other-{n:02}"), "Mend sails"))?;
        }
        let fifty = found(&scratch, "lanterns", here())?;
        assert_eq!(fifty.len(), 50);
        assert_eq!((fifty[0].as_str(), fifty[49].as_str()), ("task-00", "task-49"), "equals stand in one order");
        assert_eq!(found(&scratch, "lanterns", CandidateBounds { at_most: 3, ..here() })?.len(), 3);
        assert_eq!(found(&scratch, "lanterns", CandidateBounds { at_most: 55, ..here() })?.len(), 55);
        let beside_a_lookup = found(&scratch, "lanterns task-07", here())?;
        assert_eq!(beside_a_lookup.len(), 50, "a lookup takes no candidate's room");
        assert!(!beside_a_lookup.contains(&"task-07".to_owned()), "and is none itself");
        assert_eq!(beside_a_lookup[49], "task-50");
        Ok(())
    }

    #[test]
    fn a_record_whose_text_changed_is_brought_forward_for_its_new_words_and_not_for_its_old() -> Tested {
        let mut scratch = made_up::search_index()?;
        scratch.hand_in(&task("task-a", "Count the lanterns", "at dusk"))?;
        scratch.hand_in(&VersionedRecord { version: b"2", ..task("task-a", "Count the lamps", "at dawn") })?;
        for new in ["lamps", "dawn", "count"] {
            assert_eq!(found(&scratch, new, here())?, ["task-a"], "{new}");
        }
        for old in ["lanterns", "dusk"] {
            assert_eq!(found(&scratch, old, here())?, NONE, "{old}");
        }
        Ok(())
    }
}
