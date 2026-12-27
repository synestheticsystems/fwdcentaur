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
pub(super) fn prune(to: &Path, new: &Path, manifest: &Manifest, keep: usize) -> Result<Pruned> {
    let mut older = Vec::new();
    let mut with_the_store = Vec::new();
    let mut other_format_left = 0;
    for entry in std::fs::read_dir(to).with_context(|| format!("listing {}", to.display()))? {
        let entry = entry?;
        let path = entry.path();
        let partial = path.extension().is_some_and(|e| e == "partial");
        if path == new || partial || !entry.file_type()?.is_dir() {
            continue;
        }
        let Ok(other) = read_manifest(&path) else { continue };
        if other.host != manifest.host || other.data_dir != manifest.data_dir {
            continue;
        }
        if other.format != manifest.format {
            other_format_left += 1;
        } else if other.holds_the_store() && !manifest.holds_the_store() {
            with_the_store.push((other.taken, path));
        } else {
            older.push((other.taken, path));
        }
    }
    older.sort_by(|a, b| b.cmp(a));
    let removed: Vec<PathBuf> =
        older.split_off(keep.saturating_sub(1).min(older.len())).into_iter().map(|(_, path)| path).collect();
    for path in &removed {
        match std::fs::remove_dir_all(path) {
            Ok(()) => {}
            // A backup run at the same moment removed it first.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e).with_context(|| format!("removing the old backup {}", path.display())),
        }
    }
    older.append(&mut with_the_store);
    older.sort_by(|a, b| b.cmp(a));
    let kept = std::iter::once(new.to_path_buf()).chain(older.into_iter().map(|(_, path)| path)).collect();
    Ok(Pruned { kept, removed, other_format_left })
}
