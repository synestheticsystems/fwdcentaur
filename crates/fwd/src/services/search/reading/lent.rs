//! What the worker reads the store through, lent to it until it stops or is told to.

use crate::services::search::failures::cut_short::CutShort;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// What reads the store, for as long as the worker may.
///
/// It keeps the node, and with that the store, open. The worker is not waited for as the daemon ends, and may be in the
/// midst of a write of its own files then, which can take long. Were the store its to let go, the process would often
/// end before it did, and leave SQLite's log beside the store, as a kill does. So whoever tells the worker to stop
/// takes this back. A worker that stops for good gives it back by itself.
pub(in crate::services::search) struct Lent<R>(Mutex<Option<R>>);

impl<R> Lent<R> {
    pub(in crate::services::search) fn of(reads: R) -> Lent<R> {
        Lent(Mutex::new(Some(reads)))
    }

    /// What `work` gives with it, and a stop once it was taken back.
    pub(in crate::services::search) fn with<T>(&self, work: impl FnOnce(&mut R) -> T) -> Result<T, CutShort> {
        self.held().as_mut().map(work).ok_or(CutShort::Stopped)
    }

    /// Takes it back. This waits for the one reading that may be under way, which a stop that was set before ends.
    pub(in crate::services::search) fn take_back(&self) {
        let reads = self.held().take();
        drop(reads);
    }

    /// Nothing that is done with it leaves it half changed, so it is used after a panic too.
    fn held(&self) -> MutexGuard<'_, Option<R>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
