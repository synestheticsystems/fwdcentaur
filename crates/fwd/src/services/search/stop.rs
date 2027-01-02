//! Whether the worker is to begin nothing more.

use crate::services::search::failures::cut_short::CutShort;
use tokio::sync::watch;

/// Set once, and never taken back. It can be looked at, and waited for.
pub(in crate::services::search) struct Stop {
    is_set: watch::Sender<bool>,
}

impl Stop {
    pub(in crate::services::search) fn not_set() -> Stop {
        Stop { is_set: watch::Sender::new(false) }
    }

    pub(in crate::services::search) fn set(&self) {
        self.is_set.send_replace(true);
    }

    pub(in crate::services::search) fn is_set(&self) -> bool {
        *self.is_set.borrow()
    }

    /// Asked before anything begins: nothing does once this is set.
    pub(in crate::services::search) fn goes_on(&self) -> Result<(), CutShort> {
        match self.is_set() {
            true => Err(CutShort::Stopped),
            false => Ok(()),
        }
    }

    /// Returns once it is set.
    pub(in crate::services::search) async fn comes(&self) {
        // An error would say that it can no longer be set, and it lives as long as this is asked.
        let _ = self.is_set.subscribe().wait_for(|is_set| *is_set).await;
    }
}
