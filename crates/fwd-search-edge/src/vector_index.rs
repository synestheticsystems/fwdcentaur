//! The index that the handles share: its store, the list of what that holds, and the right to the folder.
//!
//! **One lock keeps the store and the list level.** A write holds it alone, from its first call to the database until
//! the list has followed the last, so that no search sees half of a write. A search holds it with other searches from
//! its count until the database has answered. A building does not hold it, so that searches go on beside one.
//!
//! **What follows a fault.** The contract asks that a call do all that it was asked or nothing, and the database does
//! not keep that. An operation that failed stands in its log all the same, and a removal ends at its first error with a
//! part of it done. So after an error of a write the list is read from the store again before anyone asks for it, and
//! what is then held is what is there. That much is true instead. After a panic nobody knows what the store's memory
//! is worth, so the store is let go, and only a new opening gives one again.

use crate::folder::Folder;
use crate::held::Held;
use crate::store::{Fault, Store};
use fwd_core::search_contract::modules::embedder::Fingerprint;
use fwd_core::search_contract::modules::vector_index::VectorIndexError;
use std::mem;
use std::sync::{Arc, RwLock, RwLockReadGuard, RwLockWriteGuard};

/// What an index whose store was let go says of itself, as words that follow "the vector index".
pub(crate) const LET_GO: &str = "was closed after a fault in its database, and has to be opened anew";

/// The open index. Every handle has a share in it, and it is closed with the last.
pub(crate) struct VectorIndex {
    pub holds: Fingerprint,
    kept: RwLock<Kept>,
    /// Let go after the store is closed, since the fields of a value are dropped in their order, and only with the last
    /// handle. So whoever opens the folder next meets no store that is still being closed.
    folder: Folder,
}

/// Why an ask was not answered.
pub(crate) enum Unanswered {
    /// The contract has it refused, and nothing is wrong with the index.
    Refused(VectorIndexError),
    Fault(Fault),
}

impl From<VectorIndexError> for Unanswered {
    fn from(refusal: VectorIndexError) -> Unanswered {
        Unanswered::Refused(refusal)
    }
}

impl From<Fault> for Unanswered {
    fn from(fault: Fault) -> Unanswered {
        Unanswered::Fault(fault)
    }
}

/// What an index has.
pub(crate) enum Kept {
    Open {
        /// Shared with a building, which goes on while the lock is free.
        store: Arc<Store>,
        held: Held,
    },
    /// A fault made its store useless.
    LetGo,
}

impl Kept {
    /// The store and its list, or the error of a call that needs them.
    pub fn open(&self) -> Result<(&Arc<Store>, &Held), VectorIndexError> {
        match self {
            Kept::Open { store, held } => Ok((store, held)),
            Kept::LetGo => Err(let_go()),
        }
    }

    fn open_to_write(&mut self) -> Result<(&Store, &mut Held), VectorIndexError> {
        match self {
            Kept::Open { store, held } => Ok((&**store, held)),
            Kept::LetGo => Err(let_go()),
        }
    }
}

fn let_go() -> VectorIndexError {
    VectorIndexError::Failed { what: format!("the vector index {LET_GO}"), cause: None }
}

/// The error of every call after this module itself panicked while it wrote: the list is then worth no more than the
/// store is after a panic of the database.
fn half_written<T>(_: T) -> VectorIndexError {
    VectorIndexError::Failed { what: "the vector index was left half written by a panic".to_owned(), cause: None }
}

impl VectorIndex {
    /// The index of a store that was just made, and holds nothing.
    pub fn new(store: Store, holds: Fingerprint, folder: Folder) -> VectorIndex {
        VectorIndex { holds, kept: RwLock::new(Kept::Open { store: Arc::new(store), held: Held::default() }), folder }
    }

    /// The index as it stands. No write goes on for as long as this is held.
    pub fn read(&self) -> Result<RwLockReadGuard<'_, Kept>, VectorIndexError> {
        self.kept.read().map_err(half_written)
    }

    /// Runs one write, which calls the store and has the list follow each call that held. `may_add` is the most
    /// vectors it can add to those that wait: after an error all of them count as waiting.
    pub fn write(
        &self,
        may_add: usize,
        write: impl FnOnce(&Store, &mut Held) -> Result<(), Fault>,
    ) -> Result<(), VectorIndexError> {
        let mut kept = self.kept.write().map_err(half_written)?;
        let (store, held) = kept.open_to_write()?;
        let may_wait = held.may_wait() + may_add;
        write(store, held).map_err(|fault| self.after(fault, kept, may_wait))
    }

    /// Runs one ask, which finds the store and its list on one level until it is answered. An error of the database
    /// changes nothing, since an ask writes nothing. After a panic the store is let go, as after one in a write, and it
    /// is closed when the asks beside this one have their answers.
    pub fn ask<T>(&self, ask: impl FnOnce(&Store, &Held) -> Result<T, Unanswered>) -> Result<T, VectorIndexError> {
        let answer = match &*self.read()? {
            Kept::Open { store, held } => ask(store, held),
            Kept::LetGo => return Err(VectorIndexError::NotReady(LET_GO.to_owned())),
        };
        answer.map_err(|unanswered| match unanswered {
            Unanswered::Refused(refusal) => refusal,
            Unanswered::Fault(fault) => {
                if fault.is_panic {
                    // A lock that a write poisoned makes every call an error already.
                    if let Ok(kept) = self.kept.write() {
                        self.let_go(kept, &fault);
                    }
                }
                fault.into()
            }
        })
    }

    /// Has the database build, where that is due, and takes note of what came of it.
    pub fn build(&self) -> Result<(), VectorIndexError> {
        let store = {
            let kept = self.read()?;
            let (store, held) = kept.open()?;
            if !held.is_due_to_be_built() {
                return Ok(());
            }
            Arc::clone(store)
        };
        let building = store.build();
        let mut kept = self.kept.write().map_err(half_written)?;
        // A search beside it may have met a panic meanwhile, and the store is let go.
        let (_, held) = kept.open_to_write()?;
        match building {
            Ok(building) => {
                held.built(building);
                Ok(())
            }
            Err(fault) => {
                let may_wait = held.may_wait();
                Err(self.after(fault, kept, may_wait))
            }
        }
    }

    /// Brings the index into a state that can be told after `fault`, a write's or a building's: its list read again
    /// from the store, or its store let go. Gives the fault back as the error of the call.
    fn after(&self, fault: Fault, mut kept: RwLockWriteGuard<'_, Kept>, may_wait: usize) -> VectorIndexError {
        let folder = self.folder.path().display();
        if let (false, Kept::Open { store, held }) = (fault.is_panic, &mut *kept) {
            match store.everything() {
                Ok(everything) => {
                    held.read_again(everything, may_wait);
                    tracing::warn!(%folder, said = %fault, "{}; what it holds was read from it again", fault.what());
                    return fault.into();
                }
                Err(again) => tracing::error!(%folder, said = %again, "{} after an error", again.what()),
            }
        }
        self.let_go(kept, &fault);
        fault.into()
    }

    /// Lets the store go for good, since after `fault` it is of no use.
    fn let_go(&self, mut kept: RwLockWriteGuard<'_, Kept>, fault: &Fault) {
        let store = mem::replace(&mut *kept, Kept::LetGo);
        // Closing it writes to the disk, and whoever asks need not wait for that to hear that it is gone.
        drop(kept);
        drop(store);
        tracing::error!(folder = %self.folder.path().display(), said = %fault, "the vector index {LET_GO}");
    }
}
