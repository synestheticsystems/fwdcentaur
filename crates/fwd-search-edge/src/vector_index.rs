//! The index that the handles share: its store, the list of what that holds, and the right to the folder.
//!
//! **One lock keeps the store and the list level.** A write holds it alone, from its first call to the database until
//! the list has followed the last, so that no search sees half of a write. A search holds it with other searches from
//! its count until the database has answered. A building does not hold it, so that searches go on beside one.
//!
//! **An index ends at the first error of its database in a write or in a building.** The contract asks that no search
//! see half of a write, and the database does not undo one that failed. An operation that failed stands in its log all
//! the same, a removal ends at its first error with a part of it done, and no write helps after that, since the
//! database refuses it. So the index is closed for good, and whoever fills it makes another. A panic closes it in
//! whichever call it comes, since nobody knows then what the store's memory is worth. An error of an ask does not: an
//! ask writes nothing.
//!
//! **No call begins on the store after that.** A write has the lock to itself and closes the index before it gives it
//! up. An ask and a building do not, and others can come before them to the lock that closing takes. So these say first
//! that the store has ended, which every call looks at once it has the lock. An ask that had begun by then goes on to
//! its end. A building looks again between its calls to the database, and stops there.

#[cfg(debug_assertions)]
use crate::database::staged::{self, Place};
use crate::database::store::{Fault, Store};
use crate::opening::folder::Folder;
use fwd_core::search_contract::modules::embedder::Fingerprint;
use fwd_core::search_contract::modules::vector_index::VectorIndexError;
use held::Held;
use std::mem;
use std::sync::{Arc, RwLock, RwLockReadGuard, RwLockWriteGuard};

mod asking;
mod filling;
mod held;
mod in_reach;

pub use asking::AskedIndex;
pub use filling::FilledIndex;

/// What an index says of itself once it is closed, as words that follow "the vector index".
pub(crate) const CLOSED: &str = "was closed after a fault in its database, and has to be opened anew";

/// The index. Every handle has a share in it. It is closed by a fault, or with the last of them.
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
    /// Nothing any more: a fault ended its store.
    Closed,
}

impl Kept {
    /// The store and its list, or the error of a call that needs them.
    pub fn open(&self) -> Result<(&Arc<Store>, &Held), VectorIndexError> {
        match self {
            Kept::Open { store, held } if !store.has_ended() => Ok((store, held)),
            Kept::Open { .. } | Kept::Closed => Err(refused_since_it_is_closed()),
        }
    }

    fn open_to_write(&mut self) -> Result<(&Store, &mut Held), VectorIndexError> {
        match self {
            Kept::Open { store, held } if !store.has_ended() => Ok((&**store, held)),
            Kept::Open { .. } | Kept::Closed => Err(refused_since_it_is_closed()),
        }
    }
}

fn refused_since_it_is_closed() -> VectorIndexError {
    VectorIndexError::Failed { what: format!("the vector index {CLOSED}"), cause: None }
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

    /// Runs one write, which calls the store and has the list follow each call that held. Its first error closes the
    /// index before anyone sees what stands then.
    pub fn write(&self, write: impl FnOnce(&Store, &mut Held) -> Result<(), Fault>) -> Result<(), VectorIndexError> {
        let mut kept = self.kept.write().map_err(half_written)?;
        let (store, held) = kept.open_to_write()?;
        write(store, held).map_err(|fault| {
            self.close(kept, &fault);
            fault.into()
        })
    }

    /// Runs one ask, which finds the store and its list on one level until it is answered. A panic closes the index,
    /// once the asks beside this one have their answers.
    pub fn ask<T>(&self, ask: impl FnOnce(&Store, &Held) -> Result<T, Unanswered>) -> Result<T, VectorIndexError> {
        let kept = self.read()?;
        let (store, held) = kept.open().map_err(|_| VectorIndexError::NotReady(CLOSED.to_owned()))?;
        let fault = match ask(store, held) {
            Ok(answer) => return Ok(answer),
            Err(Unanswered::Refused(refusal)) => return Err(refusal),
            Err(Unanswered::Fault(fault)) => fault,
        };
        if fault.is_panic {
            store.end();
            drop(kept);
            self.close_an_ended_store(&fault);
        }
        Err(fault.into())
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
        match store.build() {
            // An ask beside it met a panic, which closes the index.
            Ok(None) => Err(refused_since_it_is_closed()),
            Ok(Some(building)) => {
                let mut kept = self.kept.write().map_err(half_written)?;
                // That may have come after the building's last look at the store too.
                let (_, held) = kept.open_to_write()?;
                held.built(building);
                Ok(())
            }
            Err(fault) => {
                store.end();
                self.close_an_ended_store(&fault);
                Err(fault.into())
            }
        }
    }

    /// Closes the index after a fault of a call that had not the lock to itself, and that has said that the store has
    /// ended.
    fn close_an_ended_store(&self, fault: &Fault) {
        // A test holds the thread here. An error that it stages has nothing to fail.
        #[cfg(debug_assertions)]
        let _ = staged::come_by(self.folder.path(), Place::Closing);
        // A lock that a write poisoned makes every call an error already.
        if let Ok(kept) = self.kept.write() {
            self.close(kept, fault);
        }
    }

    /// Lets the store go for good after `fault`, and is the one place that logs it.
    fn close(&self, mut kept: RwLockWriteGuard<'_, Kept>, fault: &Fault) {
        let store = mem::replace(&mut *kept, Kept::Closed);
        // Closing it writes to the disk, and whoever asks need not wait for that to hear that it is gone.
        drop(kept);
        drop(store);
        let folder = self.folder.path().display();
        tracing::error!(%folder, said = %fault, "{}, and the index was closed", fault.what());
    }
}
