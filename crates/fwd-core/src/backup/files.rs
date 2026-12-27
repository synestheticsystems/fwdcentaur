//! Which files of a data folder a backup copies.

use crate::store_signpost::{is_database, SQLITE_FILE_SUFFIXES};
use anyhow::{Context as _, Result};
use std::path::{Path, PathBuf};

/// Every file under `root` a backup copies, relative to `root`, in order. Folders are walked;
/// symbolic links and what `left_out` names are skipped, and so are the files SQLite keeps beside a
/// database, whose committed content the database's own copy holds. Where the database is not among
/// the files copied, such a file is copied as it is: it may hold the only writes of a store that is
/// gone.
pub(super) fn files_under(root: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).with_context(|| format!("listing {}", folder.display()))? {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_dir() {
                folders.push(entry.path());
            } else if kind.is_file() && !left_out(&entry.file_name().to_string_lossy()) {
                files.push(entry.path().strip_prefix(root)?.to_path_buf());
            }
        }
    }
    files.sort();
    let mut copied = Vec::new();
    for file in &files {
        let database = database_beside(file).filter(|database| files.binary_search(database).is_ok());
        let covered = database.map(|database| is_database(&root.join(database))).transpose()?.unwrap_or(false);
        if !covered {
            copied.push(file.clone());
        }
    }
    Ok(copied)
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
        let files: Vec<String> = files_under(root.path())?.iter().map(|file| slashed(file)).collect();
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
}
