//! Why the worker did not come to the end of what it was doing.

use crate::services::search::reading::NotHeld;
use fwd_search::keeping::filling::FillingError;
use fwd_search::SearchIndexError;
use std::path::PathBuf;
use std::time::Duration;

/// Why a round, a sweep or another step of the worker's was cut short. A record that could not be handled for itself
/// alone cuts nothing short (`handling/failed_ids`).
#[derive(Debug, thiserror::Error)]
pub(in crate::services::search) enum CutShort {
    /// No failure: the daemon ends, and nothing more is to begin.
    #[error("it was told to stop")]
    Stopped,
    #[error("another process holds {}", .0.display())]
    FolderHeld(PathBuf),
    #[error("{0:#}")]
    NotLocked(anyhow::Error),
    /// No failure of the words, which have all that could be written.
    #[error("less than {} MiB are free on the disk of {}", .floor >> 20, .folder.display())]
    NoRoom { folder: PathBuf, floor: u64 },
    /// With how long it was waited for. What a record says seldom makes its read wait for ever, and a node that is
    /// stuck does. So nothing more is read until a pause is over, or each of thousands of records would be waited for.
    #[error("the reading of a record did not end within {0:?}")]
    ReadTooLong(Duration),
    #[error(transparent)]
    NotHeld(#[from] NotHeld),
    #[error(transparent)]
    Filling(#[from] FillingError),
}

impl CutShort {
    /// Whether another process has what the worker needs, and gives it back in its own time.
    pub(in crate::services::search) fn is_held_by_another(&self) -> bool {
        matches!(
            self,
            CutShort::FolderHeld(_)
                | CutShort::Filling(FillingError::SearchIndex(SearchIndexError::BeingFilled { .. }))
        )
    }

    /// Whether it would be so at each further try, until somebody has done something about the file of words.
    pub(in crate::services::search) fn is_for_good(&self) -> bool {
        matches!(
            self,
            CutShort::Filling(FillingError::SearchIndex(
                SearchIndexError::Damaged { .. }
                    | SearchIndexError::NewerLayout { .. }
                    | SearchIndexError::NotASearchIndex { .. }
            ))
        )
    }
}
