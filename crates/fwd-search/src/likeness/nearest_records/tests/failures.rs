//! An ask that is not answered: the model or the vector index is not there to be asked, or fails on the way.

use super::*;
use fwd_core::search_contract::bounds::CandidateBounds;
use fwd_core::search_contract::modules::embedder::{EmbedError, Fingerprint};
use fwd_core::search_contract::modules::vector::Vector;
use fwd_core::search_contract::modules::vector_index::{ReadBack, VectorIndexError, VectorIndexState};
use std::cell::Cell;

/// The vector of a query of lanterns.
fn lanterns() -> Result<QueryVector, Box<dyn std::error::Error>> {
    Ok(embed_query(&mut CountsWords::new("counts"), "lanterns")?.ok_or("a vector")?)
}

#[test]
fn a_vector_index_that_is_not_ready_or_is_another_models_is_refused_before_the_model_is_run() -> Tested {
    let mut embedder = CountsWords::new("counts");
    let to = lanterns()?;

    let vectors = ComparesAll::new("counts");
    let not_ready = vector_of_query("lanterns", &mut embedder, &vectors).map(|_| ());
    // The vector index may change after its state was looked at, so the asking is refused as well.
    let asked = nearest_records(&an_ask(), &to, &vectors).map(|_| ());
    for refused in [not_ready, asked] {
        let is_not_ready =
            matches!(&refused, Err(LikenessFailure::NotReady(why)) if why == "has not been prepared yet");
        assert!(is_not_ready, "{refused:?}");
    }

    let another = ComparesAll::new("another");
    another.hold("task-a", SearchedKind::Task, counted("lanterns"))?;
    let of_another = vector_of_query("lanterns", &mut embedder, &another).map(|_| ());
    let asked = nearest_records(&an_ask(), &to, &another).map(|_| ());
    for refused in [of_another, asked] {
        match refused {
            Err(LikenessFailure::AnotherModels { held, query }) => {
                assert_eq!((held.model.as_str(), query.model.as_str()), ("another", "counts"))
            }
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(embedder.queries_asked, [""; 0], "no model is run for an index that may not be asked");
    Ok(())
}

#[test]
fn a_query_that_the_model_makes_nothing_of_has_no_vector_to_ask_by() -> Tested {
    let vectors = ComparesAll::holding(&LANTERNS_AND)?;
    let failed = vector_of_query("nothing it knows", &mut CountsWords::new("counts"), &vectors);
    assert!(matches!(failed, Err(LikenessFailure::NoVectorForTheQuery)), "{failed:?}");
    Ok(())
}

#[test]
fn a_module_that_fails_has_its_own_error_kept() -> Tested {
    let vectors = ComparesAll::holding(&LANTERNS_AND)?;
    let mut embedder = CountsWords::new("counts");
    embedder.gives_next = Some(Err(EmbedError::new("the model stopped")));
    match vector_of_query("lanterns", &mut embedder, &vectors) {
        Err(LikenessFailure::EmbedderFailed(error)) => assert_eq!(error.to_string(), "the model stopped"),
        other => panic!("{other:?}"),
    }

    vectors.is_broken.set(true);
    let of_the_query = vector_of_query("lanterns", &mut embedder, &vectors).map(|_| ());
    let asked = nearest_records(&an_ask(), &lanterns()?, &vectors).map(|_| ());
    for failed in [of_the_query, asked] {
        match failed {
            Err(LikenessFailure::VectorIndexFailed(error)) => {
                let cause = std::error::Error::source(&error).map(|cause| cause.to_string());
                assert_eq!(cause.as_deref(), Some("the disk is gone"));
            }
            other => panic!("{other:?}"),
        }
    }
    Ok(())
}

/// A vector index that answers `left` calls as `first` does, and every later one as `then`.
struct Becomes<'a> {
    left: Cell<usize>,
    first: &'a ComparesAll,
    then: &'a ComparesAll,
}

impl Becomes<'_> {
    fn now(&self) -> &ComparesAll {
        match self.left.get().checked_sub(1) {
            Some(left) => {
                self.left.set(left);
                self.first
            }
            None => self.then,
        }
    }
}

impl NearestVectors for Becomes<'_> {
    fn state(&self) -> Result<VectorIndexState, VectorIndexError> {
        self.now().state()
    }

    fn nearest(
        &self,
        to: &Vector,
        made_by: &Fingerprint,
        within: CandidateBounds<'_>,
        left_out: &[&str],
    ) -> Result<Nearest, VectorIndexError> {
        self.now().nearest(to, made_by, within, left_out)
    }

    fn vector_of(&self, record: &str, made_by: &Fingerprint) -> Result<Option<Vector>, VectorIndexError> {
        self.now().vector_of(record, made_by)
    }

    fn read_back(&self, records: &[&str], made_by: &Fingerprint) -> Result<Vec<ReadBack>, VectorIndexError> {
        self.now().read_back(records, made_by)
    }
}

/// Answers an ask over a vector index that becomes `then` before its first call, before its second, and so on
/// until it is answered, and gives how each answer before that one failed.
fn how_an_ask_fails_when_the_index_becomes(
    then: &ComparesAll,
) -> Result<Vec<LikenessFailure>, Box<dyn std::error::Error>> {
    let first = ComparesAll::holding(&LANTERNS_AND)?;
    let work = ids(&["work-rope"]);
    let ask = LikenessAsk { lean: 0.9, lean_toward: work.clone(), left_out_of_the_leaning: work, ..an_ask() };
    let mut failures = Vec::new();
    // Its state, the two asks and the vector of what leans, and those of the five records of the leaning list. An
    // index that is as it was at each of them is asked nothing more, so the tenth ask is answered.
    for before in 0..10 {
        failures.extend(answer(&ask, &Becomes { left: before.into(), first: &first, then }).err());
        assert_eq!(failures.len(), 9.min(before + 1), "after {before} calls: {failures:?}");
    }
    Ok(failures)
}

#[test]
fn a_vector_index_that_fails_at_any_call_gives_one_failure() -> Tested {
    let broken = ComparesAll::new("counts");
    broken.is_broken.set(true);
    for failure in how_an_ask_fails_when_the_index_becomes(&broken)? {
        assert!(matches!(failure, LikenessFailure::VectorIndexFailed(_)), "{failure:?}");
    }
    Ok(())
}

#[test]
fn a_vector_index_that_is_filled_for_another_model_at_any_call_gives_one_failure() -> Tested {
    let another = ComparesAll::new("another");
    for (record, text) in LANTERNS_AND {
        another.hold(record, SearchedKind::Task, counted(text))?;
    }
    for failure in how_an_ask_fails_when_the_index_becomes(&another)? {
        assert!(matches!(failure, LikenessFailure::AnotherModels { .. }), "{failure:?}");
    }
    Ok(())
}
