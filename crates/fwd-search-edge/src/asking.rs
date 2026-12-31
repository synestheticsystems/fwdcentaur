//! Asking the index: the handle that any number of searches share.

use crate::vector_index::{Kept, VectorIndex, LET_GO};
use fwd_core::search_contract::vector_index::{VectorIndexError, VectorIndexState};
use std::sync::Arc;

/// The handle by which a vector index is asked. It stays open for as long as this lives, though the handle that fills
/// it be gone.
pub struct AskedIndex {
    index: Arc<VectorIndex>,
}

impl AskedIndex {
    pub(crate) fn of(index: Arc<VectorIndex>) -> AskedIndex {
        AskedIndex { index }
    }

    /// Whether it may be asked, and whose vectors it holds.
    pub fn state(&self) -> Result<VectorIndexState, VectorIndexError> {
        let not_ready = match &*self.index.read()? {
            Kept::Open { held, .. } => held.not_ready(),
            Kept::LetGo => Some(LET_GO.to_owned()),
        };
        Ok(VectorIndexState { not_ready, fingerprint: self.index.holds.clone() })
    }
}
