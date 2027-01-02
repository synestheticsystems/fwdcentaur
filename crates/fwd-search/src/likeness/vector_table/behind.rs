//! The index behind the table: what finds the nearest of the vectors that the table keeps.
//!
//! The table says which records have a vector, and an index is made again from it with no call to a model. So what
//! goes wrong in the index is no failure of the table. A write that the table took is one that held, and its records
//! wait for the model no more.
//!
//! After an error nobody knows what an index holds. So the table lets it go at the first one, before the call that
//! met it returns. It writes nothing more to it, and every search is told that the vector index may not be asked,
//! until another index was put behind the table. A refusal that the contract names, of an index that is not ready
//! or that holds another model's vectors, is no failure when it answers an ask.
//!
//! An index stands here in two halves. The one that is filled lies with the table, on the thread that fills it. The
//! one that is asked lies where every handle of the table finds it (`asked.rs`), and an ask under way has it too.
//! A table that lets its index go holds neither any more. An ask that lets it go can drop only the half that is asked,
//! and the other goes the next time the table is written, prepared or asked for the failure.

mod level;

use super::error::vector_index_error;
use super::file::OpenFile;
use super::VectorTable;
use fwd_core::search_contract::modules::embedder::Fingerprint;
use fwd_core::search_contract::modules::vector::Vector;
use fwd_core::search_contract::modules::vector_index::{FillVectorIndex, NearestVectors, VectorIndexError};
pub use level::Levelled;
use std::error::Error;
use std::sync::Arc;

/// Why a table with nothing behind it is not asked for the nearest, as words that follow "the vector index".
const NOTHING_BEHIND_IT: &str = "has only its table of vectors, and nothing behind it that finds the nearest";

/// An index as searches ask it.
pub(super) type IndexToAsk = Arc<dyn NearestVectors + Send + Sync>;

type Wake = Arc<dyn Fn() + Send + Sync>;

/// What went wrong in the index behind the table.
#[derive(Debug)]
pub struct IndexFailure {
    pub first: VectorIndexError,
    /// How many errors came after the first, as those of other asks that were under way.
    pub came_after: usize,
}

/// The index behind the table as it is asked, and what went wrong in it.
#[derive(Default)]
pub(super) struct IndexBehind {
    index: Option<IndexInPlace>,
    failure: Option<IndexFailure>,
    /// What is called when an ask lets the index go.
    wake: Option<Wake>,
}

/// An index that was brought level with the table, and whose vectors the two hold.
struct IndexInPlace {
    asked: IndexToAsk,
    fingerprint: Fingerprint,
}

impl IndexBehind {
    fn put(&mut self, asked: IndexToAsk, fingerprint: Fingerprint) -> Option<IndexToAsk> {
        self.index.replace(IndexInPlace { asked, fingerprint }).map(|before| before.asked)
    }

    /// Lets the index go, and gives its handle to be dropped without the lock.
    pub(super) fn let_go(&mut self) -> Option<IndexToAsk> {
        self.index.take().map(|index| index.asked)
    }

    /// The index to ask for its state, or why there is none.
    pub(super) fn to_ask(&self) -> Result<IndexToAsk, &'static str> {
        self.index.as_ref().map(|index| Arc::clone(&index.asked)).ok_or(NOTHING_BEHIND_IT)
    }

    /// The index to ask for the nearest to `to`, or the refusal.
    ///
    /// A query whose vector has another count of numbers than those of the table never gets to the index. It is its
    /// caller's mistake, and the error with which the index would answer it would let a sound index go.
    pub(super) fn to_ask_for_the_nearest(
        &self,
        to: &Vector,
        made_by: &Fingerprint,
    ) -> Result<IndexToAsk, VectorIndexError> {
        let Some(IndexInPlace { asked, fingerprint }) = &self.index else {
            return Err(VectorIndexError::NotReady(NOTHING_BEHIND_IT.to_owned()));
        };
        let numbers = to.numbers().len();
        if numbers == fingerprint.numbers {
            return Ok(Arc::clone(asked));
        }
        if made_by != fingerprint {
            return Err(another_models(fingerprint, made_by));
        }
        let what = format!("the vector of the query has {numbers} numbers, which is no vector of {fingerprint}");
        Err(VectorIndexError::Failed { what, cause: None })
    }

    pub(super) fn keep(&mut self, error: VectorIndexError) {
        match &mut self.failure {
            Some(failure) => failure.came_after += 1,
            None => self.failure = Some(IndexFailure { first: error, came_after: 0 }),
        }
    }

    /// Keeps the failure of an ask of `asked`, and lets that index go if it still stands here: another may have been
    /// put in its place since the ask began. Gives what is to be called when it did.
    pub(super) fn failed_an_ask(&mut self, asked: &IndexToAsk, error: VectorIndexError) -> Option<Wake> {
        self.keep(error);
        self.index.take_if(|index| Arc::ptr_eq(&index.asked, asked))?;
        self.wake.clone()
    }
}

/// One error for two: for whoever asked, and for whoever takes it from the table.
pub(super) fn for_two(error: VectorIndexError) -> (VectorIndexError, VectorIndexError) {
    type Cause = Arc<dyn Error + Send + Sync>;
    match error {
        VectorIndexError::NotReady(why) => (VectorIndexError::NotReady(why.clone()), VectorIndexError::NotReady(why)),
        VectorIndexError::AnotherModels { held, asked } => {
            (another_models(&held, &asked), VectorIndexError::AnotherModels { held, asked })
        }
        VectorIndexError::NoRoom { what, cause } => {
            let cause = Cause::from(cause);
            (VectorIndexError::no_room(what.clone(), Arc::clone(&cause)), VectorIndexError::no_room(what, cause))
        }
        VectorIndexError::RefusedByTheSystem { what, cause } => {
            let cause = Cause::from(cause);
            let refused = |what, cause| VectorIndexError::refused_by_the_system(what, cause);
            (refused(what.clone(), Arc::clone(&cause)), refused(what, cause))
        }
        VectorIndexError::Failed { what, cause: Some(cause) } => {
            let cause = Cause::from(cause);
            (VectorIndexError::failed(what.clone(), Arc::clone(&cause)), VectorIndexError::failed(what, cause))
        }
        VectorIndexError::Failed { what, cause: None } => {
            let failed = |what| VectorIndexError::Failed { what, cause: None };
            (failed(what.clone()), failed(what))
        }
    }
}

fn another_models(held: &Fingerprint, asked: &Fingerprint) -> VectorIndexError {
    VectorIndexError::AnotherModels { held: Box::new(held.clone()), asked: Box::new(asked.clone()) }
}

impl VectorTable {
    /// Puts an index that was brought level ([`Self::level_index`]) behind the table: as it is filled, and as it is
    /// asked. One that stands there is let go for it. An index that holds another model's vectors than the table is
    /// refused, and any is while the table is closed.
    pub fn set_index(
        &mut self,
        filled: Box<dyn FillVectorIndex + Send>,
        asked: Arc<dyn NearestVectors + Send + Sync>,
    ) -> Result<(), VectorIndexError> {
        let fingerprint = self.open_for(&*filled)?.fingerprint.clone();
        let before = self.asks.shared().behind.put(asked, fingerprint);
        self.index = Some(filled);
        drop(before);
        Ok(())
    }

    /// The first failure of the index since this was last called, and how many came after it. None of them was given
    /// by the write or the `prepare` that met it.
    ///
    /// Whoever brings an index back may have to wait until nothing of the old one is left, since a database may
    /// refuse to be opened twice. It keeps a `Weak` of the `asked` that it gave [`Self::set_index`], which is dead
    /// once the last ask of the old index has ended. The half that is filled goes with the call that failed. When it
    /// was an ask that failed, it still lies with the table, on the thread that fills it, and goes at the next
    /// write or `prepare` or as this is called. So this is called first and the `Weak` is looked at after it. It is
    /// dead as soon as the last handle begins to go, and the index may take a moment after that to close. So an opening
    /// that is refused right then because the old one is still open is no failure, and is tried again shortly.
    ///
    /// An ask that was under way when its index was let go can fail after this was called. Its failure is then the
    /// first one again, and nobody is woken for it. It has come once the `Weak` is dead, so whoever waited for that
    /// calls this once more before another index is put behind the table. Else it would be taken for that one's.
    pub fn take_failure(&mut self) -> Option<IndexFailure> {
        let failure = self.asks.shared().behind.failure.take();
        self.drop_what_an_ask_let_go();
        failure
    }

    /// Has `wake` called when an ask lets the index go, so that whoever fills the table need not look. It is called
    /// on the thread of that ask, whose search waits for it.
    pub fn when_an_ask_fails(&mut self, wake: impl Fn() + Send + Sync + 'static) {
        self.asks.shared().behind.wake = Some(Arc::new(wake));
    }

    /// Has the index behind the table do what the table has done. At any error it is let go, and the error waits in
    /// [`Self::take_failure`]: were it given to the caller, records whose vectors the table holds would go to the
    /// model again.
    pub(super) fn pass_on(&mut self, write: impl FnOnce(&mut dyn FillVectorIndex) -> Result<(), VectorIndexError>) {
        self.drop_what_an_ask_let_go();
        let Some(index) = &mut self.index else { return };
        if let Err(error) = write(&mut **index) {
            let asked = {
                let mut shared = self.asks.shared();
                shared.behind.keep(error);
                shared.behind.let_go()
            };
            self.index = None;
            drop(asked);
        }
    }

    /// The open file of a table that `index` may stand behind.
    pub(super) fn open_for(&self, index: &dyn FillVectorIndex) -> Result<&OpenFile, VectorIndexError> {
        let file = self.file.as_ref().map_err(|why| vector_index_error(Arc::clone(why)))?;
        if *index.fingerprint() != file.fingerprint {
            return Err(another_models(index.fingerprint(), &file.fingerprint));
        }
        Ok(file)
    }

    /// An ask lets go only of the half that is asked, since the other is not its thread's to drop.
    fn drop_what_an_ask_let_go(&mut self) {
        if self.asks.shared().behind.index.is_none() {
            self.index = None;
        }
    }
}

#[cfg(test)]
mod tests;
