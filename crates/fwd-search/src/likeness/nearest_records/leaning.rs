//! Leaning a query toward what is active in the searcher's session.
//!
//! The nearest records to a query say nothing of who asks. So the vector index is asked a second time,
//! from a point between the query and what the session is doing, and brings forward records that are
//! near both. It is asked twice and no more, however much is active: a search for each active thing
//! could together compare the query with more vectors than there are records.
//!
//! No text is embedded for it. What is active is records, and their vectors are held.

use crate::likeness::embedding::QueryVector;
use fwd_core::search_contract::modules::vector::Vector;
use fwd_core::search_contract::modules::vector_index::{NearestVectors, VectorIndexError};

/// A record that leans a query, and how alike the two are.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Leaner {
    pub(super) record: String,
    /// Its likeness to the query, which is its weight among those that lean it. Always above nothing.
    pub(super) likeness: f32,
    pub(super) vector: Vector,
}

/// Which of `records` lean `query`: those that have a vector that is like it at all, the most like it first,
/// and by their ids where two are as like. One whose likeness is nothing or less has nothing to say about the
/// query. In that order the query is then moved, so that the order of `records` changes no number.
pub(super) fn leaners(
    query: &QueryVector,
    vector_index: &dyn NearestVectors,
    records: &[String],
) -> Result<Vec<Leaner>, VectorIndexError> {
    let mut leaners = Vec::new();
    for record in records {
        let Some(vector) = vector_index.vector_of(record, &query.made_by)? else { continue };
        let likeness = query.vector.likeness(&vector);
        if likeness > 0.0 {
            leaners.push(Leaner { record: record.clone(), likeness, vector });
        }
    }
    leaners.sort_by(|a, b| b.likeness.total_cmp(&a.likeness).then_with(|| a.record.cmp(&b.record)));
    Ok(leaners)
}

/// `query` moved toward the average of `leaners`, each weighed by its likeness to it. `lean` says how
/// far, from 0, not at all, up to 1, all the way. None when that moves it nowhere, so that there is
/// nothing to ask a second time.
pub(super) fn moved_toward(query: &QueryVector, leaners: &[Leaner], lean: f32) -> Option<QueryVector> {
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

/// Which of `leaners`, which stand as [`leaners`] gives them, is nearest to `vector`, of those that are like it at
/// all. Of several that are as near it is the first, which is the most like the query.
pub(super) fn nearest_leaner<'a>(leaners: &'a [Leaner], vector: &Vector) -> Option<&'a str> {
    let likenesses = leaners.iter().map(|leaner| (leaner.vector.likeness(vector), leaner));
    let like_it = likenesses.filter(|(likeness, _)| *likeness > 0.0);
    // `max_by` would give the last of equals.
    let nearest = like_it.reduce(|nearest, next| if next.0 > nearest.0 { next } else { nearest });
    nearest.map(|(_, leaner)| leaner.record.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keeping::search_index::made_up::Tested;
    use crate::likeness::embedding::embed_query;
    use crate::made_up_modules::{counted, fingerprint, ComparesAll, CountsWords, LANTERNS_AND};
    use fwd_core::search_contract::modules::embedder::Fingerprint;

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
    fn what_leans_a_query_is_weighed_by_its_likeness_to_it_the_most_like_first_and_one_unlike_it_is_left_out() -> Tested
    {
        let vectors = ComparesAll::holding(&LANTERNS_AND)?;
        let query = embed_query(&mut CountsWords::new("counts"), "lantern")?.ok_or("a vector")?;
        let records = ["work-sail", "oil", "lantern-sail", "work-rope", "not-held"].map(str::to_owned);
        let likeness = |others: f32| 1.0 / (1.0 + others * others).sqrt();
        let expected = [("lantern-sail", likeness(2.0)), ("work-rope", likeness(3.0)), ("work-sail", likeness(3.0))];
        let leaners = leaners(&query, &vectors, &records)?;
        assert_eq!(leaners.iter().map(|leaner| leaner.record.as_str()).collect::<Vec<_>>(), expected.map(|(id, _)| id));
        for (leaner, (_, likeness)) in leaners.iter().zip(expected) {
            assert!((leaner.likeness - likeness).abs() < 1e-6, "{leaner:?}");
        }
        Ok(())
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
    fn what_is_nearest_is_like_the_record_at_all() {
        let query = vector(&[1.0, 1.0]);
        let leaners = [leaner("a", &query, &[1.0, 0.1]), leaner("b", &query, &[1.0, 0.0])];
        assert_eq!(nearest_leaner(&leaners, &vector(&[0.5, 0.5])), Some("a"));
        assert_eq!(nearest_leaner(&leaners, &vector(&[1.0, 0.0])), Some("b"));
        assert_eq!(nearest_leaner(&leaners[1..], &vector(&[0.0, 1.0])), None);
    }

    #[test]
    fn of_two_that_are_as_near_to_a_record_the_one_that_is_more_like_the_query_is_named() -> Tested {
        let vectors = ComparesAll::holding(&[("of-ropes", "lantern rope"), ("of-sails", "lantern sail")])?;
        let record = vector(&counted("sail rope"));
        for (query, nearest) in [("lantern lantern sail", "of-sails"), ("lantern lantern rope", "of-ropes")] {
            let query = embed_query(&mut CountsWords::new("counts"), query)?.ok_or("a vector")?;
            let leaners = leaners(&query, &vectors, &["of-ropes", "of-sails"].map(str::to_owned))?;
            assert!(leaners[0].likeness > leaners[1].likeness, "{leaners:?}");
            assert_eq!(leaners[0].vector.likeness(&record), leaners[1].vector.likeness(&record), "as near");
            assert_eq!(nearest_leaner(&leaners, &record), Some(nearest));
        }
        Ok(())
    }
}
