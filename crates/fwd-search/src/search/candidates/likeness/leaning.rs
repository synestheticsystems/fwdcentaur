//! Leaning a query toward what is active in the searcher's session.
//!
//! The nearest records to a query say nothing of who asks. So the vector index is asked a second time,
//! from a point between the query and what the session is doing, and brings forward records that are
//! near both. It is asked twice and no more, however much is active: a search for each active thing
//! could together compare the query with more vectors than there are records.
//!
//! No text is embedded for it. What is active is records, and their vectors are held.

use crate::embedding::QueryVector;
use fwd_core::search_contract::bounds::Candidate;
use fwd_core::search_contract::vector::Vector;
use fwd_core::search_contract::vector_index::{NearestVectors, VectorIndexError};
use std::collections::{HashMap, HashSet};

/// A record that leans a query, and how alike the two are.
#[derive(Debug, Clone, PartialEq)]
pub struct Leaner {
    pub record: String,
    /// Its likeness to the query, which is its weight among those that lean it. Always above nothing.
    pub likeness: f32,
    pub vector: Vector,
}

/// Which of `records` lean `query`: those that have a vector that is like it at all. One whose likeness
/// is nothing or less has nothing to say about the query.
pub fn leaners(
    query: &QueryVector,
    vector_index: &dyn NearestVectors,
    records: &[&str],
) -> Result<Vec<Leaner>, VectorIndexError> {
    let mut leaners = Vec::new();
    for record in records {
        let Some(vector) = vector_index.vector_of(record, &query.made_by)? else { continue };
        let likeness = query.vector.likeness(&vector);
        if likeness > 0.0 {
            leaners.push(Leaner { record: record.to_string(), likeness, vector });
        }
    }
    Ok(leaners)
}

/// `query` moved toward the average of `leaners`, each weighed by its likeness to it. `lean` says how
/// far, from 0, not at all, up to 1, all the way. None when that moves it nowhere, so that there is
/// nothing to ask a second time.
pub fn moved_toward(query: &QueryVector, leaners: &[Leaner], lean: f32) -> Option<QueryVector> {
    let weights: f32 = leaners.iter().map(|leaner| leaner.likeness).sum();
    if lean <= 0.0 || weights <= 0.0 {
        return None;
    }
    let mut average = vec![0.0; query.vector.numbers().len()];
    for leaner in leaners {
        for (sum, number) in average.iter_mut().zip(leaner.vector.numbers()) {
            *sum += leaner.likeness / weights * number;
        }
    }
    if average.iter().all(|number| *number == 0.0) {
        return None;
    }
    let moved = query.vector.numbers().iter().zip(&average).map(|(from, to)| from + lean * (to - from)).collect();
    // The numbers of vectors are finite, and so is every number between them.
    let vector = Vector::of(moved).ok().flatten()?;
    Some(QueryVector { vector, made_by: query.made_by.clone() })
}

/// Which records of the list `leaning` the lean brought nearer: those that rank better in it than in
/// `plain`. What was `left_out` of `leaning` is not counted in `plain`, or every record below one of those
/// would gain a rank whatever the lean did. One that `plain` does not hold stands beyond its end, no one
/// knows how far.
pub(super) fn brought_nearer(
    plain: &[Candidate],
    leaning: &[Candidate],
    left_out: &HashSet<String>,
) -> HashSet<String> {
    let may_be_in_both = plain.iter().map(|candidate| candidate.record.as_str()).filter(|id| !left_out.contains(*id));
    let ranks: HashMap<&str, u32> = may_be_in_both.zip(1..).collect();
    let rank_of = |record: &str| ranks.get(record).copied().unwrap_or(ranks.len() as u32 + 1);
    let nearer = leaning.iter().filter(|candidate| candidate.rank < rank_of(&candidate.record));
    nearer.map(|candidate| candidate.record.clone()).collect()
}

/// Which of `leaners` is nearest to `vector`, of those that are like it at all.
pub(in crate::search) fn nearest_leaner<'a>(leaners: &'a [Leaner], vector: &Vector) -> Option<&'a str> {
    let likenesses = leaners.iter().map(|leaner| (leaner.vector.likeness(vector), leaner));
    let nearest = likenesses.filter(|(likeness, _)| *likeness > 0.0).max_by(|a, b| a.0.total_cmp(&b.0));
    nearest.map(|(_, leaner)| leaner.record.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made_up_modules::fingerprint;
    use fwd_core::search_contract::embedder::Fingerprint;

    fn vector(numbers: &[f32]) -> Vector {
        Vector::of(numbers.to_vec()).unwrap().unwrap()
    }

    fn leaner(record: &str, query: &Vector, numbers: &[f32]) -> Leaner {
        let vector = vector(numbers);
        Leaner { record: record.to_owned(), likeness: query.likeness(&vector), vector }
    }

    fn near(a: &Vector, b: &[f32]) -> bool {
        a.numbers().iter().zip(vector(b).numbers()).all(|(a, b)| (a - b).abs() < 1e-6)
    }

    #[test]
    fn a_query_is_moved_by_the_lean_toward_the_average_of_what_leans_it_by_likeness() {
        let made_by: Fingerprint = fingerprint("counts");
        let query = QueryVector { vector: vector(&[1.0, 0.0]), made_by };
        // Their likenesses are 0.6 and 0.8, so the average is (0.6 (0.6, 0.8) + 0.8 (0.8, 0.6)) / 1.4.
        let leaners = [leaner("a", &query.vector, &[0.6, 0.8]), leaner("b", &query.vector, &[0.8, 0.6])];
        let average = [1.0 / 1.4, 0.96 / 1.4];
        let third = moved_toward(&query, &leaners, 1.0 / 3.0).unwrap();
        let expected = [1.0 + (average[0] - 1.0) / 3.0, average[1] / 3.0];
        assert!(near(&third.vector, &expected), "{third:?} for {expected:?}");
        assert_eq!(third.made_by, query.made_by);
        assert!(near(&moved_toward(&query, &leaners, 1.0).unwrap().vector, &average));

        assert_eq!(moved_toward(&query, &leaners, 0.0), None);
        assert_eq!(moved_toward(&query, &[], 0.5), None);
        // As like the query as each other, and pointing against each other but for it: no average is left.
        let against = [
            Leaner { likeness: 0.5, ..leaner("a", &query.vector, &[0.0, 1.0]) },
            Leaner { likeness: 0.5, ..leaner("b", &query.vector, &[0.0, -1.0]) },
        ];
        assert_eq!(moved_toward(&query, &against, 0.5), None);
    }
    #[test]
    fn a_record_is_brought_nearer_when_it_ranks_better_among_what_both_lists_may_hold() {
        let list = crate::search::made_up::ranked;
        let nearer = |plain: &[&str], leaning: &[&str], left_out: &[&str]| -> Vec<String> {
            let left_out = left_out.iter().map(|record| record.to_string()).collect();
            let mut nearer: Vec<String> = brought_nearer(&list(plain), &list(leaning), &left_out).into_iter().collect();
            nearer.sort();
            nearer
        };
        assert_eq!(nearer(&["a", "b", "c"], &["b", "a", "c"], &[]), ["b"]);
        assert_eq!(nearer(&["mine", "a", "b"], &["a", "b"], &["mine"]), [""; 0], "each only takes the place of mine");
        assert_eq!(nearer(&["mine", "a", "b"], &["b", "a"], &["mine"]), ["b"]);
        assert_eq!(nearer(&["a", "b"], &["new", "a"], &[]), ["new"]);
        assert_eq!(nearer(&["mine", "a"], &["a", "new"], &["mine"]), [""; 0], "it may have stood right behind a");
    }

    #[test]
    fn what_is_nearest_is_like_the_record_at_all() {
        let query = vector(&[1.0, 1.0]);
        let leaners = [leaner("a", &query, &[1.0, 0.1]), leaner("b", &query, &[1.0, 0.0])];
        assert_eq!(nearest_leaner(&leaners, &vector(&[0.5, 0.5])), Some("a"));
        assert_eq!(nearest_leaner(&leaners, &vector(&[1.0, 0.0])), Some("b"));
        assert_eq!(nearest_leaner(&leaners[1..], &vector(&[0.0, 1.0])), None);
    }
}
