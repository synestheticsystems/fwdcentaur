//! The page's count of its writes, for a test that reads it: the tests of a process share the one count.

use super::counted_as_writing;
use futures::FutureExt;
use std::future::pending;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// The count, held by one test at a time.
pub(crate) struct PageWrites {
    _held: MutexGuard<'static, ()>,
}

impl PageWrites {
    pub(crate) fn hold() -> PageWrites {
        static HELD: Mutex<()> = Mutex::new(());
        PageWrites { _held: HELD.lock().unwrap_or_else(PoisonError::into_inner) }
    }

    /// Runs `during` while a write of the page is under way.
    pub(crate) fn during_one<T>(&self, during: impl FnOnce() -> T) -> T {
        let mut write = Box::pin(counted_as_writing(pending::<anyhow::Result<()>>()));
        assert!(write.as_mut().now_or_never().is_none(), "it ended");
        during()
    }
}
