//! What likeness brings forward: the records whose vectors are nearest to a query's.
//!
//! Likeness rests on two modules, and either may be missing, not ready or broken. That ends no search:
//! likeness is then off, words answer alone, and the answer says why.

pub mod leaning;
pub mod two_points;

use crate::embedding::{embed_query, NoVectors, QueryVector};
use crate::{SearchIndex, SearchIndexError};
use fwd_core::search_contract::bounds::{Candidate, CandidateBounds};
use fwd_core::search_contract::embedder::{Embedder, Fingerprint};
use fwd_core::search_contract::vector_index::{NearestVectors, VectorIndexError};
use std::collections::HashSet;

/// The two modules by which likeness finds records.
pub struct LikenessModules<'a> {
    pub embedder: &'a mut dyn Embedder,
    pub vector_index: &'a dyn NearestVectors,
}

/// What finds records by likeness, or why nothing does. Whoever opens the modules knows why one is not
/// there.
pub type Likeness<'a> = Result<LikenessModules<'a>, LikenessOff>;

/// Why likeness brings nothing forward.
#[derive(Debug)]
pub enum LikenessOff {
    /// There is no embedding model to turn a query into a vector.
    NoEmbedder,
    NoVectorIndex,
    /// The vector index may not be asked yet, for the reason it gives.
    NotReady(String),
    /// The vector index holds the vectors of another model than the one that made the query's.
    AnotherModels {
        held: Box<Fingerprint>,
        query: Box<Fingerprint>,
    },
    /// The model gave nothing but zeros for the query, as for one without a word it knows.
    NoVectorForTheQuery,
    EmbedderFailed(NoVectors),
    VectorIndexFailed(VectorIndexError),
}

impl From<VectorIndexError> for LikenessOff {
    fn from(error: VectorIndexError) -> LikenessOff {
        match error {
            VectorIndexError::NotReady(why) => LikenessOff::NotReady(why),
            VectorIndexError::AnotherModels { held, asked } => LikenessOff::AnotherModels { held, query: asked },
            failed @ VectorIndexError::Failed { .. } => LikenessOff::VectorIndexFailed(failed),
        }
    }
}

impl LikenessModules<'_> {
    /// The vector of `query`. The vector index is looked at first, so that a model is not run for
    /// one that may not be asked, or not with this model's vector.
    pub fn vector_of_query(&mut self, query: &str) -> Result<QueryVector, LikenessOff> {
        let state = self.vector_index.state()?;
        if let Some(why) = state.not_ready {
            return Err(LikenessOff::NotReady(why));
        }
        let made_by = self.embedder.fingerprint();
        if state.fingerprint != *made_by {
            let (held, query) = (Box::new(state.fingerprint), Box::new(made_by.clone()));
            return Err(LikenessOff::AnotherModels { held, query });
        }
        let vector = embed_query(self.embedder, query).map_err(LikenessOff::EmbedderFailed)?;
        vector.ok_or(LikenessOff::NoVectorForTheQuery)
    }
}

impl SearchIndex {
    /// Finds the records nearest to `to`, a query's vector or any other point, or says why likeness is
    /// off. Those `left_out` are no candidates. The vector index leaves them out, so the list may be shorter
    /// than `bounds.at_most` for them.
    ///
    /// The vector index is written after the search index, so it may still have a record that is gone,
    /// or have one under a project it has left. What the search index does not hold within `bounds` is
    /// dropped.
    pub fn candidates_by_likeness(
        &self,
        vector_index: &dyn NearestVectors,
        to: &QueryVector,
        bounds: CandidateBounds<'_>,
        left_out: &HashSet<String>,
    ) -> Result<Result<Vec<Candidate>, LikenessOff>, SearchIndexError> {
        let left_out: Vec<&str> = left_out.iter().map(String::as_str).collect();
        let nearest = match vector_index.nearest(&to.vector, &to.made_by, bounds, &left_out) {
            Ok(nearest) => nearest.candidates,
            Err(error) => return Ok(Err(error.into())),
        };
        self.reading_one_state(|| {
            let mut within = Vec::new();
            for Candidate { record, .. } in nearest {
                let indexed = self.indexed_record(&record)?;
                if indexed.is_some_and(|indexed| bounds.admit(indexed.kind, &indexed.project)) {
                    within.push(record);
                }
            }
            Ok(Ok((1..).zip(within).map(|(rank, record)| Candidate { record, rank }).collect()))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made_up_modules::{counted, ComparesAll, CountsWords};
    use crate::search_index::made_up::{self, Tested, PROJECT};
    use fwd_core::search_contract::bounds::{SearchReach, SearchedKind};
    use fwd_core::search_contract::embedder::EmbedError;

    /// The records likeness finds for `query`, the best first, within `bounds` and less `left_out`.
    fn found(
        index: &SearchIndex,
        vectors: &ComparesAll,
        bounds: CandidateBounds<'_>,
        left_out: &[&str],
    ) -> Result<Vec<(String, u32)>, Box<dyn std::error::Error>> {
        let mut embedder = CountsWords::new("counts");
        let mut modules = LikenessModules { embedder: &mut embedder, vector_index: vectors };
        let to = modules.vector_of_query("lanterns").map_err(|off| format!("{off:?}"))?;
        let left_out = left_out.iter().map(|record| record.to_string()).collect();
        let found = index.candidates_by_likeness(vectors, &to, bounds, &left_out)?.map_err(|off| format!("{off:?}"))?;
        Ok(found.into_iter().map(|candidate| (candidate.record, candidate.rank)).collect())
    }

    fn ranked(records: &[&str]) -> Vec<(String, u32)> {
        records.iter().map(|record| record.to_string()).zip(1..).collect()
    }

    #[test]
    fn a_candidate_the_search_index_does_not_hold_is_dropped() -> Tested {
        let mut scratch = made_up::search_index()?;
        let vectors = ComparesAll::new("counts");
        for (record, text) in [("task-gone", "lanterns"), ("task-a", "lanterns, sail"), ("task-moved", "lantern, oil")]
        {
            vectors.hold(record, SearchedKind::Task, counted(text))?;
        }
        scratch.hand_in(&made_up::task("task-a", "Count the lanterns"))?;
        let moved = made_up::task("task-moved", "Fill the lanterns");
        scratch.hand_in(&crate::search_index::handed_in::record::VersionedRecord { project: "project-b", ..moved })?;

        let here = CandidateBounds::of(SearchReach::of(PROJECT));
        assert_eq!(found(&scratch, &vectors, here, &[])?, ranked(&["task-a"]), "ranks run from 1 without it");
        let widened = CandidateBounds { reach: here.reach.widened(), ..here };
        assert_eq!(found(&scratch, &vectors, widened, &[])?, ranked(&["task-a", "task-moved"]));
        let decisions = CandidateBounds { kinds: &[SearchedKind::Decision], ..widened };
        assert_eq!(found(&scratch, &vectors, decisions, &[])?, []);
        // It is a decision for the search index, and the vector index has not heard of it.
        scratch.hand_in(&made_up::decision("task-gone", 7, "Lanterns"))?;
        let tasks = CandidateBounds { kinds: &[SearchedKind::Task], ..here };
        assert_eq!(found(&scratch, &vectors, tasks, &[])?, ranked(&["task-a"]));
        Ok(())
    }

    #[test]
    fn a_candidate_that_was_looked_up_is_dropped() -> Tested {
        let mut scratch = made_up::search_index()?;
        let vectors = ComparesAll::new("counts");
        for (record, text) in [("task-a", "lantern"), ("task-b", "lantern, sail"), ("task-c", "lantern, sail, sail")] {
            vectors.hold(record, SearchedKind::Task, counted(text))?;
            scratch.hand_in(&made_up::task(record, text))?;
        }
        let two = CandidateBounds { at_most: 2, ..CandidateBounds::of(SearchReach::of(PROJECT)) };
        assert_eq!(found(&scratch, &vectors, two, &[])?, ranked(&["task-a", "task-b"]));
        assert_eq!(
            found(&scratch, &vectors, two, &["task-a"])?,
            ranked(&["task-b", "task-c"]),
            "and the list is whole"
        );
        let not_near = found(&scratch, &vectors, two, &["not-near"])?;
        assert_eq!(not_near, ranked(&["task-a", "task-b"]), "and no longer than asked for when that one was not near");
        Ok(())
    }

    #[test]
    fn a_vector_index_is_asked_for_as_many_as_the_bounds_have_however_many_are_left_out() -> Tested {
        let mut scratch = made_up::search_index()?;
        let vectors = ComparesAll::new("counts");
        for (record, text) in [("task-a", "lantern"), ("task-b", "lantern, sail"), ("task-c", "lantern, sail, sail")] {
            vectors.hold(record, SearchedKind::Task, counted(text))?;
            scratch.hand_in(&made_up::task(record, text))?;
        }
        vectors.comes_back_short.set(true);
        let two = CandidateBounds { at_most: 2, ..CandidateBounds::of(SearchReach::of(PROJECT)) };
        assert_eq!(found(&scratch, &vectors, two, &["task-a"])?, ranked(&["task-b"]), "short, and ranked from 1");
        assert_eq!(found(&scratch, &vectors, two, &["task-a", "task-b", "not-near"])?, []);
        assert_eq!(*vectors.asked.borrow(), [2, 2]);
        Ok(())
    }

    #[test]
    fn a_candidate_of_a_kind_that_this_build_does_not_know_is_an_error_and_is_not_left_out_in_silence() -> Tested {
        let mut scratch = made_up::search_index()?;
        let vectors = ComparesAll::new("counts");
        vectors.hold("task-a", SearchedKind::Task, counted("lantern"))?;
        scratch.hand_in(&made_up::task("task-a", "Count the lanterns"))?;
        made_up::another_connection(&scratch)?.execute("UPDATE record SET kind = 'ledger'", [])?;
        let to = embed_query(&mut CountsWords::new("counts"), "lanterns")?.ok_or("a vector")?;
        let here = CandidateBounds::of(SearchReach::of(PROJECT));
        let unknown = scratch.candidates_by_likeness(&vectors, &to, here, &HashSet::new());
        assert!(
            matches!(&unknown, Err(error) if error.to_string().contains("`ledger` is no kind of record")),
            "{unknown:?}"
        );
        Ok(())
    }

    #[test]
    fn likeness_is_off_and_says_why_when_the_vector_index_is_not_ready_or_is_another_models() -> Tested {
        let scratch = made_up::search_index()?;
        let bounds = CandidateBounds::of(SearchReach::of(PROJECT));
        let vectors = ComparesAll::new("counts");
        let mut embedder = CountsWords::new("counts");
        let to = embed_query(&mut embedder, "lanterns")?.ok_or("a vector")?;
        embedder.queries_asked.clear();
        let mut off = |vectors: &ComparesAll| {
            let modules = &mut LikenessModules { embedder: &mut embedder, vector_index: vectors };
            modules.vector_of_query("lanterns").map(|_| ())
        };

        let not_ready = off(&vectors);
        assert!(
            matches!(&not_ready, Err(LikenessOff::NotReady(why)) if why == "has not been prepared yet"),
            "{not_ready:?}"
        );
        // The vector index may change after its state was looked at, so the asking is refused as well.
        let asked = scratch.candidates_by_likeness(&vectors, &to, bounds, &HashSet::new())?;
        assert!(matches!(&asked, Err(LikenessOff::NotReady(why)) if why == "has not been prepared yet"), "{asked:?}");

        let another = ComparesAll::new("another");
        another.hold("task-a", SearchedKind::Task, counted("lanterns"))?;
        let models = |off: &LikenessOff| match off {
            LikenessOff::AnotherModels { held, query } => (held.model.clone(), query.model.clone()),
            other => panic!("{other:?}"),
        };
        let expected = ("another".to_owned(), "counts".to_owned());
        assert_eq!(models(&off(&another).unwrap_err()), expected);
        let asked = scratch.candidates_by_likeness(&another, &to, bounds, &HashSet::new())?;
        assert_eq!(models(&asked.unwrap_err()), expected);
        assert_eq!(embedder.queries_asked, [""; 0], "no model is run for an index that may not be asked");
        Ok(())
    }

    #[test]
    fn likeness_is_off_when_the_query_gives_no_vector() -> Tested {
        let vectors = ComparesAll::new("counts");
        vectors.hold("task-a", SearchedKind::Task, counted("lanterns"))?;
        let mut embedder = CountsWords::new("counts");
        let mut modules = LikenessModules { embedder: &mut embedder, vector_index: &vectors };
        let off = modules.vector_of_query("nothing it knows");
        assert!(matches!(off, Err(LikenessOff::NoVectorForTheQuery)), "{off:?}");
        Ok(())
    }

    #[test]
    fn likeness_is_off_and_keeps_the_error_when_a_module_fails() -> Tested {
        let scratch = made_up::search_index()?;
        let vectors = ComparesAll::new("counts");
        vectors.hold("task-a", SearchedKind::Task, counted("lanterns"))?;
        let mut embedder = CountsWords::new("counts");
        let to = embed_query(&mut embedder, "lanterns")?.ok_or("a vector")?;
        embedder.gives_next = Some(Err(EmbedError::new("the model stopped")));
        let mut modules = LikenessModules { embedder: &mut embedder, vector_index: &vectors };
        match modules.vector_of_query("lanterns") {
            Err(LikenessOff::EmbedderFailed(error)) => assert_eq!(error.to_string(), "the model stopped"),
            other => panic!("{other:?}"),
        }

        vectors.is_broken.set(true);
        let kept = |off: LikenessOff| match off {
            LikenessOff::VectorIndexFailed(error) => std::error::Error::source(&error).map(|cause| cause.to_string()),
            other => panic!("{other:?}"),
        };
        assert_eq!(modules.vector_of_query("lanterns").map_err(kept).unwrap_err().as_deref(), Some("the disk is gone"));
        let bounds = CandidateBounds::of(SearchReach::of(PROJECT));
        let asked = scratch.candidates_by_likeness(&vectors, &to, bounds, &HashSet::new())?;
        assert_eq!(asked.map_err(kept).unwrap_err().as_deref(), Some("the disk is gone"));
        Ok(())
    }
}
