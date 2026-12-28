//! The two asks of likeness: from the query itself, and from the query as it leans toward the session.

use super::leaning::{self, Leaner};
use super::LikenessOff;
use crate::embedding::QueryVector;
use crate::search::candidates::LookedUp;
use crate::search::searcher::Searcher;
use crate::search::SearchOptions;
use crate::{SearchIndex, SearchIndexError};
use fwd_core::search_contract::bounds::Candidate;
use fwd_core::search_contract::vector_index::NearestVectors;
use std::collections::HashSet;

/// What likeness brought forward from a query's two points.
#[derive(Debug, Default)]
pub struct ByLikeness {
    /// The nearest to the query itself.
    pub plain: Vec<Candidate>,
    /// The nearest to the query as it leans toward the session's work, and nothing when it does not.
    pub leaning: Vec<Candidate>,
    /// What leaned it.
    pub leaners: Vec<Leaner>,
    /// The records that the lean brought nearer, which the plain query ranks behind or does not bring.
    pub brought_nearer: HashSet<String>,
}

impl SearchIndex {
    /// Finds the records nearest to `query`, and those nearest to it as it leans toward the session of
    /// `searcher`, asking the vector index twice at the most. Neither list holds what was `looked_up`.
    ///
    /// `held_and_on_it`, what the session holds and the messages on it ([`Self::held_and_on_it`]), is left out
    /// of the leaning list, or it would fill with them: the query is moved toward those very records. They
    /// keep the rank the plain query gave them.
    pub fn candidates_from_two_points(
        &self,
        vector_index: &dyn NearestVectors,
        query: &QueryVector,
        searcher: &Searcher<'_>,
        held_and_on_it: &HashSet<String>,
        options: &SearchOptions<'_>,
        looked_up: &[LookedUp],
    ) -> Result<Result<ByLikeness, LikenessOff>, SearchIndexError> {
        let bounds = options.bounds(searcher);
        let mut left_out: HashSet<String> = looked_up.iter().map(|up| up.record.clone()).collect();
        let plain = match self.candidates_by_likeness(vector_index, query, bounds, &left_out)? {
            Ok(plain) => plain,
            Err(off) => return Ok(Err(off)),
        };
        // A query that does not lean needs no vector of what is active.
        if options.lean <= 0.0 {
            return Ok(Ok(ByLikeness { plain, ..ByLikeness::default() }));
        }
        let leaners = match leaning::leaners(query, vector_index, &searcher.leans_toward()) {
            Ok(leaners) => leaners,
            Err(error) => return Ok(Err(error.into())),
        };
        let Some(point) = leaning::moved_toward(query, &leaners, options.lean) else {
            return Ok(Ok(ByLikeness { plain, ..ByLikeness::default() }));
        };
        left_out.extend(held_and_on_it.iter().cloned());
        let leaning = self.candidates_by_likeness(vector_index, &point, bounds, &left_out)?;
        Ok(leaning.map(|leaning| {
            let brought_nearer = leaning::brought_nearer(&plain, &leaning, &left_out);
            ByLikeness { plain, leaning, leaners, brought_nearer }
        }))
    }
}
