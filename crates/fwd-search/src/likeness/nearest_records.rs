//! The records that are nearest to a query: the half of a search by likeness that needs vectors.
//!
//! An embedding model and a vector index are each held by one process, and a search may run in any. So a
//! search calls neither. It makes one ask ([`LikenessAsk`]), and whoever holds the two answers it here. What it
//! gives are ids, and nothing here opens the search index: what of them that index holds within reach is the
//! search's to see, by the one state of it that its whole answer rests on.
//!
//! It takes two calls, [`vector_of_query`] and [`nearest_records`]. Only the first runs the model, which embeds
//! records as well and serves one caller at a time, so whoever holds it can let it go between the two.

mod failure;
mod leaning;

pub use failure::LikenessFailure;

use crate::likeness::embedding::{embed_query, QueryVector};
use fwd_core::search_contract::bounds::Candidate;
use fwd_core::search_contract::likeness::{LeaningRecord, LikenessAsk, NearestRecords};
use fwd_core::search_contract::modules::embedder::Embedder;
use fwd_core::search_contract::modules::vector_index::{Nearest, NearestVectors};

/// The vector of `query`. The vector index is looked at first, so that a model is not run for one that may not
/// be asked, or not with this model's vector.
pub fn vector_of_query(
    query: &str,
    embedder: &mut dyn Embedder,
    vector_index: &dyn NearestVectors,
) -> Result<QueryVector, LikenessFailure> {
    let state = vector_index.state()?;
    if let Some(why) = state.not_ready {
        return Err(LikenessFailure::NotReady(why));
    }
    let made_by = embedder.fingerprint();
    if state.fingerprint != *made_by {
        let (held, query) = (Box::new(state.fingerprint), Box::new(made_by.clone()));
        return Err(LikenessFailure::AnotherModels { held, query });
    }
    let vector = embed_query(embedder, query).map_err(LikenessFailure::EmbedderFailed)?;
    vector.ok_or(LikenessFailure::NoVectorForTheQuery)
}

/// Answers `ask`, whose query has the vector `query`: the records nearest to it, and those nearest to it as it
/// leans. The vector index is asked for the nearest twice at the most. Whatever fails on the way, there is one
/// failure and no half answer.
///
/// How many records wait for a vector is left open. Whoever keeps the vectors knows that
/// ([`Filling::waiting`](crate::keeping::filling::Filling::waiting)), and fills it in.
pub fn nearest_records(
    ask: &LikenessAsk,
    query: &QueryVector,
    vector_index: &dyn NearestVectors,
) -> Result<NearestRecords, LikenessFailure> {
    let near =
        |to: &QueryVector, left_out: &[&str]| vector_index.nearest(&to.vector, &to.made_by, ask.bounds(), left_out);
    let mut left_out: Vec<&str> = ask.left_out.iter().map(String::as_str).collect();
    let plain = near(query, &left_out)?;
    let mut found = NearestRecords {
        plain_short_by: short_by(&plain, ask.at_most),
        plain: plain.candidates.into_iter().map(|candidate| candidate.record).collect(),
        leaning: Vec::new(),
        leaned_toward: Vec::new(),
        waiting: None,
        leaning_short_by: 0,
    };
    // A query that does not lean needs no vector of what it could lean toward.
    if ask.lean <= 0.0 {
        return Ok(found);
    }
    let leaners = leaning::leaners(query, vector_index, &ask.lean_toward)?;
    let Some(point) = leaning::moved_toward(query, &leaners, ask.lean) else { return Ok(found) };

    left_out.extend(ask.left_out_of_the_leaning.iter().map(String::as_str));
    let leaning = near(&point, &left_out)?;
    found.leaning_short_by = short_by(&leaning, ask.at_most);
    for Candidate { record, .. } in leaning.candidates {
        let vector = vector_index.vector_of(&record, &query.made_by)?;
        let nearest_to = vector.and_then(|vector| leaning::nearest_leaner(&leaners, &vector).map(str::to_owned));
        found.leaning.push(LeaningRecord { record, nearest_to });
    }
    found.leaned_toward = leaners.into_iter().map(|leaner| leaner.record).collect();
    Ok(found)
}

/// How many of `at_most` places `nearest` left empty that a record in reach could have filled.
///
/// The searcher is told this number, so it may say nothing of a record that the searcher has no access to. It
/// rests on what the index counted within the bounds of this very ask, and on no other count: not on how
/// many vectors there are, and not on an ask with wider bounds.
fn short_by(nearest: &Nearest, at_most: u32) -> u32 {
    let could_have_come = u32::try_from(nearest.in_reach).map_or(at_most, |in_reach| in_reach.min(at_most));
    could_have_come.saturating_sub(nearest.candidates.len() as u32)
}

#[cfg(test)]
mod tests;
