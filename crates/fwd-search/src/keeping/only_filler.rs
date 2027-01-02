//! One process fills a file of derived data at a time.
//!
//! Two that each hand in what they read of the store would take turns at writing older over newer,
//! and the sweep of one would take out what the other had just written. So whoever opens such a file to
//! fill it holds a lock for as long as it has it open, and a second is refused. Whoever only reads the file
//! needs no such lock: it reads beside the one that fills.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};

/// The right to fill one file, held until it is dropped. It is the operating system's lock on another
/// file beside it, so it goes with the process that holds it, however that ends. The file of the lock
/// stays, empty: one that was removed could be locked by two.
pub(crate) struct OnlyFiller {
    _lock: File,
}

/// Why the right to fill a file was not given. Each kind of file has its own sentence for it.
#[derive(Debug)]
pub(crate) enum NotTheOnlyFiller {
    /// Another has it.
    AnotherFills,
    /// The lock at `path` could not be taken.
    Lock { path: PathBuf, source: std::io::Error },
}

impl OnlyFiller {
    /// Takes the right to fill the file at `path`.
    pub(crate) fn of(path: &Path) -> Result<OnlyFiller, NotTheOnlyFiller> {
        let lock_path = lock_path(path);
        let file = OpenOptions::new().create(true).truncate(false).write(true).open(&lock_path);
        let locked = file.map_err(TryLockError::Error).and_then(|file| file.try_lock().map(|()| file));
        match locked {
            Ok(lock) => Ok(OnlyFiller { _lock: lock }),
            Err(TryLockError::WouldBlock) => Err(NotTheOnlyFiller::AnotherFills),
            Err(TryLockError::Error(source)) => Err(NotTheOnlyFiller::Lock { path: lock_path, source }),
        }
    }
}

/// The file's own path with `.lock` after it.
fn lock_path(path: &Path) -> PathBuf {
    let mut lock = path.as_os_str().to_owned();
    lock.push(".lock");
    PathBuf::from(lock)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keeping::search_index::made_up::Tested;

    #[test]
    fn a_file_is_filled_by_one_until_that_one_is_done_and_another_file_beside_it_by_another() -> Tested {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("one.sqlite");
        let first = OnlyFiller::of(&path).map_err(|refused| format!("{refused:?}"))?;
        assert!(matches!(OnlyFiller::of(&path), Err(NotTheOnlyFiller::AnotherFills)));
        assert!(OnlyFiller::of(&folder.path().join("other.sqlite")).is_ok());
        drop(first);
        assert!(OnlyFiller::of(&path).is_ok());
        Ok(())
    }

    #[test]
    fn a_lock_that_cannot_be_made_is_not_said_to_be_anothers_and_is_named() -> Tested {
        let folder = tempfile::tempdir()?;
        match OnlyFiller::of(&folder.path().join("not-there/one.sqlite")) {
            Err(NotTheOnlyFiller::Lock { path, .. }) => {
                assert_eq!(path, folder.path().join("not-there/one.sqlite.lock"))
            }
            other => panic!("no lock can be made in a folder that is not there: {:?}", other.map(|_| ())),
        }
        Ok(())
    }
}
