//! What a query's words bring forward: the records that hold them, by the full-text index.

use super::lookup::{self, LookedUp};
use super::query::{Query, WordsToAsk};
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
    /// Whether more records hold its words than the bounds let be brought forward.
    pub more_match: bool,
    /// The query's words, in the full-text index's own language, and none for a query without one. Its common words
    /// are among them where the others found nothing. They were then asked for too, or were not because likeness
    /// brought records, which may hold one all the same.
    pub(crate) words_asked: Option<String>,
}

/// What the words of a query find before its common words have been asked for.
pub(crate) struct FoundByRarerWords {
    pub(crate) found: FoundByWords,
    /// The query with its common words, where they may still be asked for: it has some, and nothing was found without
    /// them.
    with_common: Option<String>,
}

impl FoundByRarerWords {
    /// What was found, where the common words are not asked for since records were found in another way.
    pub(crate) fn with_common_words_unasked(self) -> FoundByWords {
        let FoundByRarerWords { mut found, with_common } = self;
        found.words_asked = with_common.or(found.words_asked);
        found
    }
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
    /// brings none forward by itself, unless the rest of the query finds nothing: it brings no
    /// candidate forward, and names no record of the kinds asked for. An address that names a record
    /// is no such word, however many records hold it. A part between double quotes is one alternative,
    /// and brings forward the records that hold it as a phrase. Nothing in a query is read as syntax.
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
        self.reading_one_state(|| {
            let by_rarer_words = self.candidates_by_rarer_words(query, formerly, bounds)?;
            self.or_by_common_words(by_rarer_words, bounds)
        })
    }

    /// The first step of [`Self::candidates_by_words`], which asks for no common word. Whoever finds records in
    /// another way too looks there before the second, [`Self::or_by_common_words`].
    pub(crate) fn candidates_by_rarer_words(
        &self,
        query: &str,
        formerly: &[(&str, &str)],
        bounds: CandidateBounds<'_>,
    ) -> Result<FoundByRarerWords, SearchIndexError> {
        let query = Query::of(query);
        self.reading(|conn| {
            let (mut looked_up, mut naming) = (Vec::<LookedUp>::new(), Vec::new());
            for (address, record) in lookup::looked_up(conn, &query, formerly, bounds.reach)? {
                naming.push(address);
                if !looked_up.iter().any(|up| up.record == record) {
                    looked_up.push(LookedUp { record, named_by: address.named_by() });
                }
            }
            // Counted for the first word that is asked about, and for a query of phrases not at all.
            let mut half = None;
            let is_common = |word: &str| {
                let all = || conn.query_row("SELECT count(*) FROM record", [], |row| row.get::<_, i64>(0));
                let half = match half {
                    Some(half) => half,
                    None => *half.insert(all()? / 2),
                };
                is_common(conn, word, half)
            };
            let WordsToAsk { without_common, with_common } = query.words_to_ask(&naming, is_common)?;
            let (candidates, more_match) = match &without_common {
                Some(words) => holding_one_of(conn, words, bounds, &looked_up)?,
                None => (Vec::new(), false),
            };
            // Whether anything was found is known only here, within the bounds. A record that the query names is
            // found, and what holds a common word would be noise after it. Its name is never common, however many
            // records hold it.
            let nothing_found = candidates.is_empty() && !lookup::one_is_of(conn, &looked_up, bounds.kinds)?;
            let found = FoundByWords { looked_up, candidates, more_match, words_asked: without_common };
            Ok(FoundByRarerWords { found, with_common: with_common.filter(|_| nothing_found) })
        })
    }

    /// The second step: asks the query again with its common words, where it has some and found nothing without them.
    /// They are left out to keep noise down, which must never be why nothing is found. So where something was found in
    /// another way, this step is not taken ([`FoundByRarerWords::with_common_words_unasked`]).
    pub(crate) fn or_by_common_words(
        &self,
        by_rarer_words: FoundByRarerWords,
        bounds: CandidateBounds<'_>,
    ) -> Result<FoundByWords, SearchIndexError> {
        let FoundByRarerWords { mut found, with_common } = by_rarer_words;
        if let Some(words) = with_common {
            (found.candidates, found.more_match) =
                self.reading(|conn| holding_one_of(conn, &words, bounds, &found.looked_up))?;
            found.words_asked = Some(words);
        }
        Ok(found)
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

/// The records within `bounds` that hold one of `words_asked`, the best first, without those that were `looked_up`,
/// and whether there are more of them than the bounds let be brought forward.
fn holding_one_of(
    conn: &Connection,
    words_asked: &str,
    bounds: CandidateBounds<'_>,
    looked_up: &[LookedUp],
) -> rusqlite::Result<(Vec<Candidate>, bool)> {
    // As many more are read as were looked up, so that leaving those out leaves the list whole, and one more, which
    // tells that the list is not all there is.
    let read = i64::from(bounds.at_most) + looked_up.len() as i64 + 1;
    let holding: Vec<String> = conn
        .prepare_cached(&holding_the_words(bounds.kinds))?
        .query_map(params![words_asked, bounds.reach.only_project(), read], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut holding = holding.into_iter().filter(|record| !looked_up.iter().any(|up| up.record == *record));
    let kept = (1..=bounds.at_most).zip(holding.by_ref());
    let candidates = kept.map(|(rank, record)| Candidate { record, rank }).collect();
    Ok((candidates, holding.next().is_some()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keeping::search_index::handed_in::record::{RecordFields, VersionedRecord};
    use crate::keeping::search_index::made_up::{self, Scratch, Tested, PROJECT};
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
    fn a_word_that_most_records_hold_brings_none_forward_beside_a_rarer_one_that_does() -> Tested {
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

    /// The tasks of [`most_count`] that hold "count", which is a common word there.
    const ALL_THAT_COUNT: [&str; 3] = ["task-a", "task-b", "task-c"];

    /// Three tasks that count, and two records that do not: a decision, and a task of another project.
    fn most_count() -> Result<Scratch, Box<dyn std::error::Error>> {
        let mut scratch = made_up::search_index()?;
        for (id, title) in ALL_THAT_COUNT.into_iter().zip(["Count the crates", "Count the ropes", "Count sails"]) {
            scratch.hand_in(&made_up::task(id, title))?;
        }
        scratch.hand_in(&made_up::decision("decision-7", 7, "Lanterns hang on the quay"))?;
        scratch.hand_in(&VersionedRecord { project: "project-b", ..made_up::task("far-away", "Oil the hinges") })?;
        Ok(scratch)
    }

    #[test]
    fn a_common_word_is_asked_for_where_the_rest_of_the_query_finds_nothing() -> Tested {
        let scratch = most_count()?;
        let tasks = CandidateBounds { kinds: &[SearchedKind::Task], ..here() };
        for (query, bounds, brought, why) in [
            ("count zebra", here(), &ALL_THAT_COUNT[..], "no record holds the other word"),
            ("count \"hang the quay\"", here(), &ALL_THAT_COUNT, "no record holds the phrase"),
            ("count lanterns", here(), &["decision-7"], "the other word brings a record"),
            ("count \"hang on the quay\"", here(), &["decision-7"], "the phrase does"),
            ("count lanterns", tasks, &ALL_THAT_COUNT, "what holds the other word is of another kind"),
            ("count \"hang on the quay\"", tasks, &ALL_THAT_COUNT, "and so is what holds the phrase"),
            ("count hinges", here(), &ALL_THAT_COUNT, "what holds the other word is out of reach"),
            ("count far-away", here(), &ALL_THAT_COUNT, "and so is the record that the query names"),
            ("zebra", here(), &NONE, "nothing was left out"),
        ] {
            let mut found = found(&scratch, query, bounds)?;
            found.sort();
            assert_eq!(found, brought, "{query}: {why}");
        }
        Ok(())
    }

    #[test]
    fn a_common_word_is_not_asked_for_beside_a_named_record_unless_that_is_of_a_kind_not_asked_for() -> Tested {
        let scratch = most_count()?;
        let tasks = CandidateBounds { kinds: &[SearchedKind::Task], ..here() };
        let formerly = [("aZ-9_bQ7", "decision-7")];
        for query in ["count D7", "count decision-7", "count aZ-9_bQ7"] {
            for (bounds, brought) in [(here(), &NONE[..]), (tasks, &ALL_THAT_COUNT)] {
                let found = scratch.candidates_by_words(query, &formerly, bounds)?;
                let named: Vec<&str> = found.looked_up.iter().map(|up| up.record.as_str()).collect();
                assert_eq!(named, ["decision-7"], "{query}");
                let mut candidates: Vec<&str> = found.candidates.iter().map(|c| c.record.as_str()).collect();
                candidates.sort();
                assert_eq!(candidates, brought, "{query}, of {:?}", bounds.kinds);
            }
        }
        Ok(())
    }

    #[test]
    fn a_name_of_a_record_is_asked_for_and_is_not_common_however_many_records_hold_it() -> Tested {
        let mut scratch = made_up::search_index()?;
        scratch.hand_in(&made_up::decision("decision-7", 7, "Lanterns hang on the quay"))?;
        for id in ALL_THAT_COUNT {
            scratch.hand_in(&made_up::task(id, "Count by D7, and by aZ-9_bQ7 before"))?;
        }
        scratch.hand_in(&made_up::task("task-ropes", "Count ropes"))?;
        let formerly = [("aZ-9_bQ7", "decision-7")];
        for query in ["count D7", "count aZ-9_bQ7", "D7", "aZ-9_bQ7"] {
            let found = scratch.candidates_by_words(query, &formerly, here())?;
            let mut candidates: Vec<&str> = found.candidates.iter().map(|c| c.record.as_str()).collect();
            candidates.sort();
            assert_eq!(candidates, ALL_THAT_COUNT, "{query}: what names it, and not what only counts");
        }
        // A number that names no decision is a word like any other.
        scratch.hand_in(&VersionedRecord { version: b"2", ..made_up::decision("decision-7", 8, "Lanterns") })?;
        assert_eq!(found(&scratch, "count D7", here())?.len(), 4, "both words are common");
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
    fn words_bring_forward_as_many_as_the_bounds_allow_and_fifty_where_they_name_no_number() -> Tested {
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
        let beside_a_lookup = found(&scratch, "lanterns task-07", here())?;
        assert_eq!(beside_a_lookup.len(), 50, "a lookup takes no candidate's room");
        assert!(!beside_a_lookup.contains(&"task-07".to_owned()), "and is none itself");
        assert_eq!(beside_a_lookup[49], "task-50");
        Ok(())
    }

    #[test]
    fn what_words_find_says_whether_more_records_hold_them_than_are_brought_forward() -> Tested {
        let mut scratch = made_up::search_index()?;
        for n in 0..4 {
            scratch.hand_in(&made_up::task(&format!("task-{n}"), "Count the lanterns"))?;
            // As many without the word, so that it is not common.
            scratch.hand_in(&made_up::task(&format!("other-{n}"), "Mend sails"))?;
        }
        for (query, at_most, brought, more_match) in [
            ("lanterns", 3, 3, true),
            ("lanterns", 4, 4, false),
            ("lanterns", 5, 4, false),
            ("lanterns task-3", 2, 2, true),
            // Three hold the word beside the one that is looked up, which is no candidate.
            ("lanterns task-3", 3, 3, false),
            ("anchors", 3, 0, false),
        ] {
            let found = scratch.candidates_by_words(query, &[], CandidateBounds { at_most, ..here() })?;
            assert_eq!((found.candidates.len(), found.more_match), (brought, more_match), "{query} by {at_most}");
        }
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
