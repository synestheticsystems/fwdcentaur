//! One process fills a search index at a time.
//!
//! Two that each hand in what they read of the store would take turns at writing older over newer,
//! and the sweep of one would take out what the other had just written. So whoever opens the search
//! index to fill it holds a lock for as long as it has it open, and a second is refused. A search
//! needs no such lock: it reads beside the one that fills.

use crate::SearchIndexError;
use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};

/// The right to fill one search index, held until it is dropped. It is the operating system's lock
/// on a file beside the search index, so it goes with the process that holds it, however that ends.
/// The file stays, empty: one that was removed could be locked by two.
pub(in crate::search_index) struct OnlyFiller {
    _lock: File,
}

impl OnlyFiller {
    /// Takes the right to fill the search index at `path`, and an error when another has it.
    pub(super) fn of(path: &Path) -> Result<OnlyFiller, SearchIndexError> {
        let lock_path = lock_path(path);
        let file = OpenOptions::new().create(true).truncate(false).write(true).open(&lock_path);
        let locked = file.map_err(TryLockError::Error).and_then(|file| file.try_lock().map(|()| file));
        match locked {
            Ok(lock) => Ok(OnlyFiller { _lock: lock }),
            Err(TryLockError::WouldBlock) => Err(SearchIndexError::BeingFilled { path: path.to_path_buf() }),
            Err(TryLockError::Error(source)) => Err(SearchIndexError::Lock { path: lock_path, source }),
        }
    }
}

/// The search index's own path with `.lock` after it.
fn lock_path(path: &Path) -> PathBuf {
    let mut lock = path.as_os_str().to_owned();
    lock.push(".lock");
    PathBuf::from(lock)
}

#[cfg(test)]
mod tests {
    use crate::search_index::file::layout::LAYOUT;
    use crate::search_index::made_up::{self, Tested};
    use crate::{SearchIndex, SearchIndexError};

    #[test]
    fn a_second_filler_is_refused_until_the_first_is_done_and_a_search_is_not() -> Tested {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("search.sqlite");
        let mut first = SearchIndex::open(&path)?;
        first.hand_in(&made_up::task("task-a", "Count the lanterns"))?;

        assert!(matches!(SearchIndex::open(&path), Err(SearchIndexError::BeingFilled { .. })));
        assert_eq!(made_up::holding(&SearchIndex::open_read_only(&path)?, "lanterns")?, ["task-a"]);
        first.hand_in(&made_up::task("task-b", "Trim the lanterns"))?;

        drop(first);
        assert_eq!(made_up::holding(&SearchIndex::open(&path)?, "lanterns")?, ["task-a", "task-b"]);
        Ok(())
    }

    #[test]
    fn a_build_that_would_empty_the_file_is_refused_before_it_does_while_an_older_build_fills_it() -> Tested {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("search.sqlite");
        let mut older = SearchIndex::open(&path)?;
        older.hand_in(&made_up::task("task-a", "Count the lanterns"))?;
        older.conn.pragma_update(None, "user_version", LAYOUT - 1)?;

        assert!(matches!(SearchIndex::open(&path), Err(SearchIndexError::BeingFilled { .. })));
        assert_eq!(made_up::holding(&older, "lanterns")?, ["task-a"]);
        Ok(())
    }
}
