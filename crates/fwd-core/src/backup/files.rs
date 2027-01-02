//! Which files of a data folder a backup copies: none of what fwd's search keeps there
//! (`Paths::search_dir`), since all of it can be made again.

use crate::project::{SEARCH_FOLDER, STORE_FILE};
use crate::store_signpost::{is_database, SQLITE_FILE_SUFFIXES};
use anyhow::{Context as _, Result};
use std::path::{Path, PathBuf};

/// The files under a data folder as a backup takes them, relative to it and in order.
pub(super) struct FilesUnder {
    pub(super) copied: Vec<PathBuf>,
    /// What stands beside a link at the store's name as SQLite's own files stand beside a database, and is
    /// not copied.
    pub(super) beside_the_linked_store: Vec<PathBuf>,
}

/// The files under `root` as a backup takes them. Folders are walked, but for the one at the top that
/// fwd's search keeps, and what `left_out` names is skipped. A symbolic link is followed only where it
/// stands at the store's name and leads to a file, since the daemon hosts the store it leads to; any
/// other is skipped.
///
/// The files SQLite keeps beside a database are skipped too, whose committed content the database's own
/// copy holds. A linked store has its own beside the file the link leads to: one beside the link is not
/// its, and SQLite would play it into the copy. That one may hold the only writes of a store that was
/// moved away, so it is named instead. Where the database is not among the files copied, such a file is
/// copied as it is: it may hold the only writes of a store that is gone.
pub(super) fn files_under(root: &Path) -> Result<FilesUnder> {
    let (store, search) = (root.join(STORE_FILE), root.join(SEARCH_FOLDER));
    let mut files = Vec::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        // Search's folder, at the top of the data folder alone, is passed over: what it holds can all be
        // made again. It is passed over before it is listed, so that a file that comes or goes in it
        // meanwhile fails no backup.
        if folder == search {
            continue;
        }
        for entry in std::fs::read_dir(&folder).with_context(|| format!("listing {}", folder.display()))? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let path = entry.path();
            let linked_store = kind.is_symlink() && path == store && path.is_file();
            if kind.is_dir() {
                folders.push(path);
            } else if (kind.is_file() || linked_store) && !left_out(&entry.file_name().to_string_lossy()) {
                files.push(path.strip_prefix(root)?.to_path_buf());
            }
        }
    }
    files.sort();
    let (mut copied, mut beside_the_linked_store) = (Vec::new(), Vec::new());
    for file in &files {
        let beside = database_beside(file).filter(|name| files.binary_search(name).is_ok()).map(|name| root.join(name));
        match beside {
            Some(database) if is_database(&database)? => {
                if database.is_symlink() {
                    beside_the_linked_store.push(file.clone());
                }
            }
            _ => copied.push(file.clone()),
        }
    }
    Ok(FilesUnder { copied, beside_the_linked_store })
}

/// The name of the database that `file`, by its own name, is kept beside.
fn database_beside(file: &Path) -> Option<PathBuf> {
    let name = file.file_name()?.to_str()?;
    let database = SQLITE_FILE_SUFFIXES.iter().find_map(|suffix| name.strip_suffix(suffix))?;
    Some(file.with_file_name(database))
}

/// The files a backup leaves out by their names: logs (`daemon.log`, and the per-project logs of
/// earlier builds), lock files, and files a writer is still writing (`.tmp`).
fn left_out(name: &str) -> bool {
    name.ends_with(".log") || name.contains(".log.") || [".lock", ".tmp"].iter().any(|suffix| name.ends_with(suffix))
}

#[cfg(test)]
mod tests {
    use super::super::slashed;
    use super::*;

    #[test]
    fn logs_locks_and_temporary_files_are_left_out() {
        for name in ["daemon.log", "daemon.log.legacy", "fwdd.log", "projects.toml.lock", "checkouts.json.tmp"] {
            assert!(left_out(name), "{name}");
        }
        for name in
            ["store-0.10.sqlite", "store-0.10.sqlite-wal", "checkouts.json", "checkouts.json.corrupt", "identity.toml"]
        {
            assert!(!left_out(name), "{name}");
        }
    }

    #[test]
    fn a_file_sqlite_keeps_beside_a_database_is_left_out_only_where_the_database_is_copied() -> Result<()> {
        let root = tempfile::tempdir()?;
        let database = [b"SQLite format 3\0".as_slice(), b"and pages"].concat();
        std::fs::write(root.path().join("with.sqlite"), database)?;
        std::fs::write(root.path().join("text.sqlite"), "no database")?;
        for name in ["with", "text", "gone"] {
            for suffix in SQLITE_FILE_SUFFIXES {
                std::fs::write(root.path().join(format!("{name}.sqlite{suffix}")), "writes")?;
            }
        }
        let files: Vec<String> = files_under(root.path())?.copied.iter().map(|file| slashed(file)).collect();
        assert_eq!(
            files,
            [
                "gone.sqlite-journal",
                "gone.sqlite-shm",
                "gone.sqlite-wal",
                "text.sqlite",
                "text.sqlite-journal",
                "text.sqlite-shm",
                "text.sqlite-wal",
                "with.sqlite",
            ]
        );
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_followed_at_the_stores_name_alone_and_only_to_a_file() -> Result<()> {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir()?;
        let elsewhere = tempfile::tempdir()?;
        std::fs::write(elsewhere.path().join("a-file"), "text")?;
        std::fs::create_dir(root.path().join("projects"))?;
        let store = root.path().join(STORE_FILE);
        for name in ["notes", "projects/store-0.10.sqlite"] {
            symlink(elsewhere.path().join("a-file"), root.path().join(name))?;
        }
        for (leads_to, copied) in [("a-file", vec![PathBuf::from(STORE_FILE)]), ("nothing", vec![]), ("", vec![])] {
            symlink(elsewhere.path().join(leads_to), &store)?;
            assert_eq!(files_under(root.path())?.copied, copied, "a link to {leads_to:?}");
            std::fs::remove_file(&store)?;
        }
        Ok(())
    }
}
