//! A search whose modules of likeness are missing, or fail on the way.

use super::*;
use fwd_core::search_contract::bounds::Candidate;
use fwd_core::search_contract::embedder::{EmbedError, Fingerprint};
use fwd_core::search_contract::vector::Vector;
use fwd_core::search_contract::vector_index::{VectorIndexError, VectorIndexState};

#[test]
fn a_search_whose_likeness_is_off_answers_by_words_and_says_so() -> Tested {
    let mut indexes = Indexes::with(&LANTERNS_AND)?;
    let options = no_dial();
    let absent = indexes.index.search("sail", &unbound(&[]), &options, Err(LikenessOff::NoEmbedder), Some(0))?;
    assert_eq!(records(&absent.lines), ["work-sail", "lantern-sail"]);
    assert!(matches!(absent.likeness_off, Some(LikenessOff::NoEmbedder)));

    indexes.embedder.gives_next = Some(Err(EmbedError::new("the model stopped")));
    let failed = indexes.search("sail", &unbound(&[]), &options)?;
    assert_eq!(records(&failed.lines), ["work-sail", "lantern-sail"]);
    assert!(matches!(failed.likeness_off, Some(LikenessOff::EmbedderFailed(_))));

    let on = indexes.search("sail", &unbound(&[]), &options)?;
    assert!(on.likeness_off.is_none());
    assert!(on.lines.len() > 2);
    Ok(())
}

/// A vector index that answers `left` calls as `first` does, and every later one as `then`.
struct Becomes<'a> {
    left: std::cell::Cell<usize>,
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
    ) -> Result<Vec<Candidate>, VectorIndexError> {
        self.now().nearest(to, made_by, within)
    }

    fn vector_of(&self, record: &str, made_by: &Fingerprint) -> Result<Option<Vector>, VectorIndexError> {
        self.now().vector_of(record, made_by)
    }
}

/// Searches with a vector index that becomes `then` before its first call, before its second, and so on
/// until one search ends with likeness on, and gives why it was off in each before that. A search whose
/// likeness is off is answered as by words alone.
fn why_likeness_is_off_when_it_becomes(then: &ComparesAll) -> Result<Vec<LikenessOff>, Box<dyn std::error::Error>> {
    let mut indexes = Indexes::with(&LANTERNS_AND)?;
    let active = [holds("work-rope")];
    let options = SearchOptions { lean: 0.9, ..no_dial() };
    let by_words =
        indexes.index.search("lantern", &with_active(&active), &options, Err(LikenessOff::NoVectorIndex), Some(0))?;
    let mut why = Vec::new();
    loop {
        let vectors = Becomes { left: why.len().into(), first: &indexes.vectors, then };
        let modules = LikenessModules { embedder: &mut indexes.embedder, vector_index: &vectors };
        let answer = indexes.index.search("lantern", &with_active(&active), &options, Ok(modules), Some(0))?;
        let Some(off) = answer.likeness_off else { break };
        assert_eq!(records(&answer.lines), records(&by_words.lines), "after {} calls", why.len());
        assert!(answer.lines.iter().all(|line| line.near.is_none()), "after {} calls", why.len());
        assert_eq!(answer.asked.leaned_toward, []);
        why.push(off);
    }
    // Its state, the two queries, the vector that leans, and one for a line that leaning put higher.
    assert!(why.len() >= 5, "{why:?}");
    Ok(why)
}

#[test]
fn a_vector_index_that_fails_at_any_call_leaves_the_answer_to_words() -> Tested {
    let broken = ComparesAll::new("counts");
    broken.is_broken.set(true);
    for off in why_likeness_is_off_when_it_becomes(&broken)? {
        assert!(matches!(off, LikenessOff::VectorIndexFailed(_)), "{off:?}");
    }
    Ok(())
}

#[test]
fn a_vector_index_that_is_filled_for_another_model_during_a_search_leaves_the_answer_to_words() -> Tested {
    let another = ComparesAll::new("another");
    for (record, text) in LANTERNS_AND {
        another.hold(record, SearchedKind::Task, counted(text))?;
    }
    for off in why_likeness_is_off_when_it_becomes(&another)? {
        assert!(matches!(off, LikenessOff::AnotherModels { .. }), "{off:?}");
    }
    Ok(())
}
