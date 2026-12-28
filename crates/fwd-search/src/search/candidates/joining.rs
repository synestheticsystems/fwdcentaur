//! Joining what words and what likeness brought forward into one list, the order by text.

use fwd_core::search_contract::bounds::Candidate;
use std::collections::HashMap;

/// What is added to a rank before it counts, so that the first few of a list do not outweigh a record
/// that both lists hold (reciprocal rank fusion, with its usual number).
const RANKS_ADDED: f64 = 60.0;

/// A record that was brought forward, and where each list has it.
#[derive(Debug, Clone, PartialEq)]
pub struct Joined {
    pub record: String,
    /// Its rank by words.
    pub by_words: Option<u32>,
    /// Its rank by likeness to the query as it was asked.
    pub plain: Option<u32>,
    /// Its rank by likeness to the query as it leans toward the session's work.
    pub leaning: Option<u32>,
    /// What its ranks come to.
    pub score: f64,
}

impl Joined {
    /// Its rank by likeness, the better of the two. The two lists are one voice beside the words.
    fn by_likeness(&self) -> Option<u32> {
        self.plain.into_iter().chain(self.leaning).min()
    }
}

fn score(by_words: Option<u32>, by_likeness: Option<u32>) -> f64 {
    by_words.into_iter().chain(by_likeness).map(|rank| 1.0 / (RANKS_ADDED + f64::from(rank))).sum()
}

/// Joins what words, the plain query and the leaning query brought forward, the best first. A record
/// scores 1/(60 + its rank) for each of words and likeness that found it. Equal sums stand by the
/// better rank by words, a record that words found before one that they did not, and then by the id.
pub fn join<'a>(by_words: &'a [Candidate], plain: &'a [Candidate], leaning: &'a [Candidate]) -> Vec<Joined> {
    let mut joined: HashMap<&str, Joined> = HashMap::new();
    let mut of = |candidate: &'a Candidate, put: fn(&mut Joined, u32)| {
        let record = candidate.record.clone();
        let nowhere = Joined { record, by_words: None, plain: None, leaning: None, score: 0.0 };
        put(joined.entry(&candidate.record).or_insert(nowhere), candidate.rank);
    };
    by_words.iter().for_each(|candidate| of(candidate, |found, rank| found.by_words = Some(rank)));
    plain.iter().for_each(|candidate| of(candidate, |found, rank| found.plain = Some(rank)));
    leaning.iter().for_each(|candidate| of(candidate, |found, rank| found.leaning = Some(rank)));
    let mut joined: Vec<Joined> = joined.into_values().collect();
    for found in &mut joined {
        found.score = score(found.by_words, found.by_likeness());
    }
    joined.sort_by(|a, b| best_first(a, a.score, b, b.score));
    joined
}

/// The best match without the session: the first of `joined` had the query never leaned.
pub(in crate::search) fn best_without_the_session(joined: &[Joined]) -> Option<&Joined> {
    let without = |found: &Joined| score(found.by_words, found.plain);
    joined.iter().filter(|found| without(found) > 0.0).min_by(|a, b| best_first(a, without(a), b, without(b)))
}

fn best_first(a: &Joined, a_score: f64, b: &Joined, b_score: f64) -> std::cmp::Ordering {
    let by_words = |found: &Joined| found.by_words.unwrap_or(u32::MAX);
    b_score.total_cmp(&a_score).then(by_words(a).cmp(&by_words(b))).then_with(|| a.record.cmp(&b.record))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::made_up::ranked as list;

    fn records(joined: &[Joined]) -> Vec<&str> {
        joined.iter().map(|found| found.record.as_str()).collect()
    }

    #[test]
    fn a_record_in_both_lists_stands_above_one_that_is_as_high_in_one_alone() {
        let joined = join(&list(&["words-1", "both", "words-3"]), &list(&["near-1", "both"]), &[]);
        assert_eq!(records(&joined), ["both", "words-1", "near-1", "words-3"]);
        let scores: Vec<f64> = joined.iter().map(|found| found.score).collect();
        assert_eq!(scores, [2.0 / 62.0, 1.0 / 61.0, 1.0 / 61.0, 1.0 / 63.0]);

        let apart = join(&list(&["words-1", "words-2"]), &list(&["near-1", "near-2"]), &[]);
        assert_eq!(records(&apart), ["words-1", "near-1", "words-2", "near-2"]);
        assert_eq!(apart[3].score, 1.0 / 62.0);
    }

    #[test]
    fn equal_sums_stand_by_the_rank_by_words_and_then_by_the_id() {
        // 1 and 2 in either order come to one sum, and so do the first of each list.
        let joined = join(&list(&["b", "a"]), &list(&["a", "b"]), &[]);
        assert_eq!(records(&joined), ["b", "a"], "the better rank by words");
        assert_eq!(records(&join(&list(&["z"]), &list(&["a"]), &[])), ["z", "a"], "one that words found");
        let level = [Candidate { record: "z".into(), rank: 1 }, Candidate { record: "a".into(), rank: 1 }];
        assert_eq!(records(&join(&[], &level, &[])), ["a", "z"], "the smaller id");
    }

    #[test]
    fn a_record_ranks_by_the_better_of_its_two_ranks_by_likeness() {
        let plain = list(&["plain-1", "leaned-up", "leaned-down"]);
        let joined = join(&[], &plain, &list(&["leaned-up", "leaning-2", "new-3", "leaned-down"]));
        let of = |record: &str| joined.iter().find(|found| found.record == record).unwrap();
        assert_eq!(of("leaned-up").score, 1.0 / 61.0, "one voice, and not the sum of two");
        assert_eq!(of("leaned-down").score, 1.0 / 63.0);
    }

    #[test]
    fn the_best_match_without_the_session_is_the_first_had_the_query_never_leaned() {
        let joined = join(&list(&["a", "b"]), &list(&["c", "b"]), &list(&["d", "a", "c"]));
        assert_eq!(joined[0].record, "a", "the leaning list puts it first");
        assert_eq!(best_without_the_session(&joined).map(|found| found.record.as_str()), Some("b"));
        assert_eq!(best_without_the_session(&join(&[], &[], &list(&["d"]))), None);
    }
}
