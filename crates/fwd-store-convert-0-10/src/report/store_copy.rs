use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::files::folder::NEW_STORE;
use crate::files::{sha256_of, FileError};

#[derive(Debug, thiserror::Error)]
pub enum StoreCopyError {
    #[error("copying the new store into the report, {0}")]
    File(#[from] FileError),
    #[error("the copy of the new store in the report has the SHA-256 {copy}, and the store has {store}")]
    Unlike { copy: String, store: String },
}

/// The new store as the judge passed it, for what looks into it later: a daemon writes into the one that it
/// serves. Its SHA-256 stands beside it, in the form that `shasum -c` reads. It is removed when this is dropped, so
/// that one that is there is of a run that ended well, or of one that was killed.
#[derive(Debug)]
pub struct StoreCopy {
    /// Those that were made here, and no other that stands under one of the two names.
    files: Vec<PathBuf>,
    is_kept: bool,
}

impl StoreCopy {
    pub(super) fn of(store: &Path, sha256: &str, folder: &Path) -> Result<Self, StoreCopyError> {
        let [copy, sum] = [NEW_STORE.to_owned(), format!("{NEW_STORE}.sha256")].map(|name| folder.join(name));
        let mut made = Self { files: Vec::new(), is_kept: false };
        let mut from = File::open(store).map_err(FileError::at(store))?;
        let permissions = from.metadata().map_err(FileError::at(store))?.permissions();
        let mut to = made.file(&copy)?;
        io::copy(&mut from, &mut to).and_then(|_| to.set_permissions(permissions)).map_err(FileError::at(&copy))?;
        let copied = sha256_of(&copy)?;
        if copied != sha256 {
            return Err(StoreCopyError::Unlike { copy: copied, store: sha256.to_owned() });
        }
        let line = format!("{copied}  {NEW_STORE}\n");
        made.file(&sum)?.write_all(line.as_bytes()).map_err(FileError::at(&sum))?;
        Ok(made)
    }

    /// Makes the file `path`, where nothing is yet: one that is there could be the former store by another name.
    fn file(&mut self, path: &Path) -> Result<File, FileError> {
        let file = File::create_new(path).map_err(FileError::at(path))?;
        self.files.push(path.to_owned());
        Ok(file)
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
    use std::fs::Permissions;
    use std::os::unix::fs::PermissionsExt;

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

    #[test]
    fn a_file_that_came_under_a_name_of_the_copy_is_left_as_it_is_and_no_copy_is_there() {
        for name in ["store-0.10.sqlite", "store-0.10.sqlite.sha256"] {
            let scratch = TempDir::new().unwrap();
            let [store, former, report] = ["store", "former", "report"].map(|name| scratch.path().join(name));
            fs::write(&store, "a store").unwrap();
            fs::write(&former, "the former one").unwrap();
            fs::create_dir(&report).unwrap();
            let link = report.join(name);
            fs::hard_link(&former, &link).unwrap();
            let copied = StoreCopy::of(&store, &sha256_of(&store).unwrap(), &report);
            assert_eq!(fs::read_to_string(&former).unwrap(), "the former one", "by {name}");
            assert!(matches!(&copied, Err(StoreCopyError::File(file)) if file.path == link), "{copied:?}");
            assert_eq!(fs::read_dir(&report).unwrap().map(|entry| entry.unwrap().path()).collect::<Vec<_>>(), [link]);
        }
    }

    #[test]
    fn a_copy_has_the_permissions_of_the_store() {
        let scratch = TempDir::new().unwrap();
        let store = scratch.path().join("store");
        let report = scratch.path().join("report");
        fs::write(&store, "a store").unwrap();
        fs::create_dir(&report).unwrap();
        for mode in [0o600, 0o440] {
            fs::set_permissions(&store, Permissions::from_mode(mode)).unwrap();
            let _copy = StoreCopy::of(&store, &sha256_of(&store).unwrap(), &report).unwrap();
            let copied = fs::metadata(report.join("store-0.10.sqlite")).unwrap().permissions().mode();
            assert_eq!(copied & 0o777, mode);
        }
    }
}
