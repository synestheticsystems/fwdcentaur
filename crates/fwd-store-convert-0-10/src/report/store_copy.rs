use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::folder::{sha256_of, FolderError, NEW_STORE};

#[derive(Debug, thiserror::Error)]
pub enum StoreCopyError {
    #[error("copying the new store into the report, {path}: {error}")]
    Io { path: PathBuf, error: io::Error },
    #[error(transparent)]
    Folder(#[from] FolderError),
    #[error("the copy of the new store in the report has the SHA-256 {copy}, and the store has {store}")]
    Unlike { copy: String, store: String },
}

/// The new store as the judge passed it, for what looks into it later: a daemon writes into the one that it
/// serves. Its SHA-256 stands beside it, in the form that `shasum -c` reads. It is removed when this is dropped, so
/// that one that is there is of a run that ended well, or of one that was killed.
#[derive(Debug)]
pub struct StoreCopy {
    files: [PathBuf; 2],
    is_kept: bool,
}

impl StoreCopy {
    pub(super) fn of(store: &Path, sha256: &str, folder: &Path) -> Result<Self, StoreCopyError> {
        let made = Self {
            files: [NEW_STORE.to_owned(), format!("{NEW_STORE}.sha256")].map(|name| folder.join(name)),
            is_kept: false,
        };
        let [copy, sum] = &made.files;
        fs::copy(store, copy).map_err(|error| StoreCopyError::Io { path: copy.clone(), error })?;
        let copied = sha256_of(copy)?;
        if copied != sha256 {
            return Err(StoreCopyError::Unlike { copy: copied, store: sha256.to_owned() });
        }
        let line = format!("{copied}  {NEW_STORE}\n");
        fs::write(sum, line).map_err(|error| StoreCopyError::Io { path: sum.clone(), error })?;
        Ok(made)
    }

    pub fn keep(mut self) {
        self.is_kept = true;
    }
}

impl Drop for StoreCopy {
    fn drop(&mut self) {
        if self.is_kept {
            return;
        }
        for file in &self.files {
            match fs::remove_file(file) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => {
                    // Where nobody hears it any longer there is nobody to tell.
                    let _ = writeln!(io::stderr(), "{} is left behind, and can be removed: {error}", file.display());
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    #[test]
    fn a_copy_stands_beside_its_checksum_where_it_is_kept_and_is_gone_where_it_is_not() {
        let scratch = TempDir::new().unwrap();
        let [store, report] = ["store", "report"].map(|name| scratch.path().join(name));
        fs::write(&store, "a store").unwrap();
        fs::create_dir(&report).unwrap();
        let sum = sha256_of(&store).unwrap();
        let there = || fs::read_dir(&report).unwrap().count();

        let copy = StoreCopy::of(&store, &sum, &report).unwrap();
        assert_eq!(there(), 2);
        drop(copy);
        assert_eq!(there(), 0);

        let another = "0".repeat(64);
        assert!(matches!(StoreCopy::of(&store, &another, &report), Err(StoreCopyError::Unlike { .. })));
        assert_eq!(there(), 0);

        StoreCopy::of(&store, &sum, &report).unwrap().keep();
        assert_eq!(fs::read_to_string(report.join("store-0.10.sqlite")).unwrap(), "a store");
        let beside = fs::read_to_string(report.join("store-0.10.sqlite.sha256")).unwrap();
        assert_eq!(beside, format!("{sum}  store-0.10.sqlite\n"));
    }
}
