//! Which backups of a data folder stay once a new one is written: the newest of this build's format, up
//! to the number to keep, and every one that holds the store where the new one does not.

use super::{read_manifest, Manifest};
use anyhow::{Context as _, Result};
use std::path::{Path, PathBuf};

/// What pruning did: the backups kept, newest first, the ones removed, and how many of another
/// format it left alone.
pub(super) struct Pruned {
    pub(super) kept: Vec<PathBuf>,
    pub(super) removed: Vec<PathBuf>,
    pub(super) other_format_left: usize,
}

/// Removes the oldest backups of `manifest`'s data folder taken on its machine from `to`, so that
/// `keep` remain with `new` among them. A folder counts only when its manifest names the same
/// machine, data folder and format: nothing else in `to`, whether another machine's backups, another
/// data folder's, one in another format, a partial backup or a folder of the person's, is counted or
/// removed.
///
/// Where `new` does not hold the store, each older one that does stays too, beyond `keep`: what `new`
/// has in its place brings no record back, and the daemon makes no store where one is gone, so the
/// backups after it hold none either.
///
/// A backup newer than `new` counts and stays. Another run into `to` at the same moment took it, and
/// removes `new` where it is one too many: were each to remove the other's, none would remain.
pub(super) fn prune(to: &Path, new: &Path, manifest: &Manifest, keep: usize) -> Result<Pruned> {
    let new = (manifest.taken, new.to_path_buf());
    let mut older = Vec::new();
    let mut newer = Vec::new();
    let mut with_the_store = Vec::new();
    let mut other_format_left = 0;
    for entry in std::fs::read_dir(to).with_context(|| format!("listing {}", to.display()))? {
        let entry = entry?;
        let path = entry.path();
        let partial = path.extension().is_some_and(|e| e == "partial");
        if path == new.1 || partial || !entry.file_type()?.is_dir() {
            continue;
        }
        let Ok(other) = read_manifest(&path) else { continue };
        if other.host != manifest.host || other.data_dir != manifest.data_dir {
            continue;
        }
        let backup = (other.taken, path);
        if other.format != manifest.format {
            other_format_left += 1;
        } else if other.holds_the_store() && !manifest.holds_the_store() {
            with_the_store.push(backup);
        } else if backup > new {
            newer.push(backup);
        } else {
            older.push(backup);
        }
    }
    older.sort_by(|a, b| b.cmp(a));
    let places = keep.saturating_sub(1 + newer.len()).min(older.len());
    let removed: Vec<PathBuf> = older.split_off(places).into_iter().map(|(_, path)| path).collect();
    for path in &removed {
        match std::fs::remove_dir_all(path) {
            Ok(()) => {}
            // A backup run at the same moment removed it first.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e).with_context(|| format!("removing the old backup {}", path.display())),
        }
    }
    let mut kept = [vec![new], newer, with_the_store, older].concat();
    kept.sort_by(|a, b| b.cmp(a));
    let kept = kept.into_iter().map(|(_, path)| path).collect();
    Ok(Pruned { kept, removed, other_format_left })
}

#[cfg(test)]
mod tests {
    use super::super::{Entry, FORMAT, MANIFEST};
    use super::*;
    use crate::project::STORE_FILE;

    /// What a backup has at the store's name.
    #[derive(Clone, Copy)]
    enum AtTheStoresName {
        TheStore,
        AText,
        Nothing,
    }
    use AtTheStoresName::{AText, Nothing, TheStore};

    /// Backups of one data folder in `to`, each a folder with its manifest alone, named after when it
    /// was taken.
    struct Backups {
        to: tempfile::TempDir,
    }

    impl Backups {
        fn taken(backups: impl IntoIterator<Item = (i64, AtTheStoresName)>) -> Result<Backups> {
            let to = tempfile::tempdir()?;
            for (taken, holds) in backups {
                let backup = to.path().join(taken.to_string());
                std::fs::create_dir(&backup)?;
                std::fs::write(backup.join(MANIFEST), serde_json::to_vec(&Backups::manifest(taken, holds))?)?;
            }
            Ok(Backups { to })
        }

        fn manifest(taken: i64, holds: AtTheStoresName) -> Manifest {
            let entry = |database| Entry { path: STORE_FILE.into(), bytes: 1, sha256: String::new(), database };
            let files = match holds {
                TheStore => vec![entry(true)],
                AText => vec![entry(false)],
                Nothing => Vec::new(),
            };
            let (host, data_dir) = ("a-machine".into(), PathBuf::from("/data"));
            Manifest { format: FORMAT, taken, host, data_dir, projects: Vec::new(), files }
        }

        /// What the backup taken at `new` keeps and removes as it prunes, by when each was taken.
        fn pruned_by(&self, new: i64, keep: usize) -> Result<[Vec<String>; 2]> {
            let to = self.to.path();
            let new = to.join(new.to_string());
            let Pruned { kept, removed, .. } = prune(to, &new, &read_manifest(&new)?, keep)?;
            assert!(kept.iter().all(|path| path.exists()) && !removed.iter().any(|path| path.exists()));
            Ok([kept, removed].map(|paths| {
                paths.iter().map(|path| path.strip_prefix(to).expect("in it").display().to_string()).collect()
            }))
        }
    }

    /// Two runs at one moment into one folder each find the other's finished backup there.
    #[test]
    fn a_backup_never_removes_one_newer_than_itself() -> Result<()> {
        let backups = Backups::taken([(1, TheStore), (2, TheStore)])?;
        assert_eq!(backups.pruned_by(1, 1)?, [vec!["2", "1"], vec![]], "the newer run's stays");
        assert_eq!(backups.pruned_by(2, 1)?, [["2"], ["1"]], "and one of the two remains");
        Ok(())
    }

    #[test]
    fn a_newer_backup_takes_one_of_the_places_to_keep() -> Result<()> {
        let backups = Backups::taken([1, 2, 3].map(|taken| (taken, TheStore)))?;
        assert_eq!(backups.pruned_by(2, 2)?, [vec!["3", "2"], vec!["1"]]);
        Ok(())
    }

    #[test]
    fn a_backup_with_the_store_removes_older_ones_with_it_and_without() -> Result<()> {
        let backups = Backups::taken([(1, TheStore), (2, Nothing), (3, TheStore)])?;
        assert_eq!(backups.pruned_by(3, 1)?, [vec!["3"], vec!["2", "1"]]);
        Ok(())
    }

    /// A text at the store's name is what is left where the store is gone, and brings no record back.
    #[test]
    fn a_backup_without_the_store_removes_older_ones_without_it_alone() -> Result<()> {
        for new in [Nothing, AText] {
            let backups = Backups::taken([(1, TheStore), (2, AText), (3, Nothing), (4, new)])?;
            assert_eq!(backups.pruned_by(4, 1)?, [["4", "1"], ["3", "2"]]);
        }
        Ok(())
    }
}
