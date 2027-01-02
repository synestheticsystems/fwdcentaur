//! A made-up vector index of two halves, for a test that puts one behind a table of vectors.

use super::{ComparesAll, Written};
use fwd_core::search_contract::bounds::{CandidateBounds, SearchedKind};
use fwd_core::search_contract::modules::embedder::Fingerprint;
use fwd_core::search_contract::modules::vector::Vector;
use fwd_core::search_contract::modules::vector_index::{
    FillVectorIndex, Nearest, NearestVectors, ReadBack, RecordVector, VectorFacts, VectorIndexError, VectorIndexState,
};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// A [`ComparesAll`] that is shared between threads. Each clone is a handle of the one index: a table fills one and
/// asks another, and the test keeps a third, by which it sees what became of the index and has it fail.
#[derive(Clone)]
pub(crate) struct SharedIndex {
    fingerprint: Fingerprint,
    shared: Arc<Mutex<Shared>>,
}

type MakesAnError = Box<dyn Fn() -> VectorIndexError + Send>;

struct Shared {
    index: ComparesAll,
    /// Gives the error of every call, and is none while it works.
    fails_with: Option<MakesAnError>,
    during_the_next_ask: Option<Box<dyn FnOnce() + Send>>,
    times_asked: usize,
}

impl SharedIndex {
    pub(crate) fn new(model: &str) -> SharedIndex {
        SharedIndex::of(ComparesAll::new(model))
    }

    /// One that is new and empty, for the vectors of `fingerprint`.
    pub(crate) fn made_for(fingerprint: Fingerprint) -> SharedIndex {
        SharedIndex::of(ComparesAll::made_for(fingerprint))
    }

    fn of(index: ComparesAll) -> SharedIndex {
        let fingerprint = index.fingerprint.clone();
        let shared = Shared { index, fails_with: None, during_the_next_ask: None, times_asked: 0 };
        SharedIndex { fingerprint, shared: Arc::new(Mutex::new(shared)) }
    }

    /// The index as it is once it was closed and opened again: it holds what it held, is not prepared, and nothing
    /// was asked of it or written into it yet.
    pub(crate) fn opened_anew(&self) -> SharedIndex {
        let index = ComparesAll::made_for(self.fingerprint.clone());
        index.rows.replace(self.shared().index.rows.borrow().clone());
        SharedIndex::of(index)
    }

    /// The two halves, as they are put behind a table.
    pub(crate) fn halves(&self) -> (Box<dyn FillVectorIndex + Send>, Arc<dyn NearestVectors + Send + Sync>) {
        (Box::new(self.clone()), Arc::new(self.clone()))
    }

    /// How many handles there are beside this one.
    pub(crate) fn other_handles(&self) -> usize {
        Arc::strong_count(&self.shared) - 1
    }

    /// Has every call from now on fail with this sentence, or work again.
    pub(crate) fn fails_with(&self, sentence: Option<&'static str>) {
        self.shared().fails_with =
            sentence.map(|sentence| -> MakesAnError { Box::new(move || VectorIndexError::failed(sentence, sentence)) });
    }

    /// Has every call from now on give the error that `error` makes.
    pub(crate) fn fails_by(&self, error: impl Fn() -> VectorIndexError + Send + 'static) {
        self.shared().fails_with = Some(Box::new(error));
    }

    /// Has it answer so many calls more, and fail at each after them.
    pub(crate) fn breaks_after(&self, calls: usize) {
        self.shared().index.breaks_after.set(Some(calls));
    }

    /// Has the next ask do `work` when it has begun and before it is answered. The index is not locked meanwhile, so
    /// `work` may fill it, ask it, or have it fail.
    pub(crate) fn during_the_next_ask(&self, work: impl FnOnce() + Send + 'static) {
        self.shared().during_the_next_ask = Some(Box::new(work));
    }

    /// How often it was asked for its state or for the nearest.
    pub(crate) fn times_asked(&self) -> usize {
        self.shared().times_asked
    }

    /// The records it holds, by id, with whether each has a vector.
    pub(crate) fn records(&self) -> Vec<(String, bool)> {
        self.shared().index.records()
    }

    /// What was written into it, in the order of the calls.
    pub(crate) fn written(&self) -> Vec<Written> {
        self.shared().index.written.borrow().clone()
    }

    fn shared(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn call<T>(&self, call: impl FnOnce(&ComparesAll) -> Result<T, VectorIndexError>) -> Result<T, VectorIndexError> {
        let shared = self.shared();
        match &shared.fails_with {
            Some(error) => Err(error()),
            None => call(&shared.index),
        }
    }

    fn ask<T>(&self, ask: impl FnOnce(&ComparesAll) -> Result<T, VectorIndexError>) -> Result<T, VectorIndexError> {
        let work = {
            let mut shared = self.shared();
            shared.times_asked += 1;
            shared.during_the_next_ask.take()
        };
        if let Some(work) = work {
            work();
        }
        self.call(ask)
    }
}

impl FillVectorIndex for SharedIndex {
    fn fingerprint(&self) -> &Fingerprint {
        &self.fingerprint
    }

    fn held(&self) -> Result<Vec<VectorFacts>, VectorIndexError> {
        self.call(|index| index.held())
    }

    fn held_for(&self, record: &str) -> Result<Option<VectorFacts>, VectorIndexError> {
        self.call(|index| index.held_for(record))
    }

    fn put(&mut self, made: &[RecordVector]) -> Result<(), VectorIndexError> {
        self.call(|mut index| index.put(made))
    }

    fn change_facts(&mut self, record: &str, project: &str, kind: SearchedKind) -> Result<(), VectorIndexError> {
        self.call(|mut index| index.change_facts(record, project, kind))
    }

    fn take_out(&mut self, records: &[&str]) -> Result<(), VectorIndexError> {
        self.call(|mut index| index.take_out(records))
    }

    fn prepare(&mut self) -> Result<(), VectorIndexError> {
        self.call(|mut index| index.prepare())
    }
}

impl NearestVectors for SharedIndex {
    fn state(&self) -> Result<VectorIndexState, VectorIndexError> {
        self.ask(|index| index.state())
    }

    fn nearest(
        &self,
        to: &Vector,
        made_by: &Fingerprint,
        within: CandidateBounds<'_>,
        left_out: &[&str],
    ) -> Result<Nearest, VectorIndexError> {
        self.ask(|index| index.nearest(to, made_by, within, left_out))
    }

    fn vector_of(&self, record: &str, made_by: &Fingerprint) -> Result<Option<Vector>, VectorIndexError> {
        self.ask(|index| index.vector_of(record, made_by))
    }

    fn read_back(&self, records: &[&str], made_by: &Fingerprint) -> Result<Vec<ReadBack>, VectorIndexError> {
        self.ask(|index| index.read_back(records, made_by))
    }
}
