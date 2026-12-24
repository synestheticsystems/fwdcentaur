//! The data folder around a store: the file by which a build of fwd tells that the store moved, the lists of a
//! project's checkouts, which hold ids of records, and everything else, which is as it was.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::Value as Json;

use crate::comparison::JsonIds;
use crate::findings::{Check, Findings, Side};
use crate::store::{FileError, SIDECARS};

/// The store of an old folder. In a new one a file of the name stands that no build reads as a store.
pub const OLD_STORE: &str = "store.sqlite";
pub const NEW_STORE: &str = "store-0.10.sqlite";

/// What that file begins with. The words after it are for a person who opens it.
const SIGNPOST: &[u8] = b"fwd store: store-0.10.sqlite\n";

#[derive(Debug, thiserror::Error)]
pub enum FolderError {
    #[error("{0} is no folder")]
    Absent(PathBuf),
    #[error("{path}: {source}")]
    Unread { path: PathBuf, source: io::Error },
    #[error(transparent)]
    Store(#[from] FileError),
}

pub struct DataFolder {
    path: PathBuf,
    /// By their paths from the folder.
    files: BTreeSet<PathBuf>,
    /// What is neither a file nor a folder.
    others: BTreeSet<PathBuf>,
}

impl DataFolder {
    /// Lists the folder. One in which a database was not closed is refused, since what stands beside the
    /// database would be missed.
    pub fn read(path: &Path) -> Result<Self, FolderError> {
        if !path.is_dir() {
            return Err(FolderError::Absent(path.to_owned()));
        }
        let mut folder = Self { path: path.to_owned(), files: BTreeSet::new(), others: BTreeSet::new() };
        folder.list(Path::new(""))?;
        for file in &folder.files {
            let name = file.to_string_lossy();
            let database = SIDECARS.iter().find_map(|ending| name.strip_suffix(ending));
            if database.is_some_and(|database| folder.files.contains(Path::new(database))) {
                return Err(FileError::NotClosed(folder.path.join(file)).into());
            }
        }
        Ok(folder)
    }

    fn list(&mut self, below: &Path) -> Result<(), FolderError> {
        let path = self.path.join(below);
        let unread = |source| FolderError::Unread { path: path.clone(), source };
        for entry in fs::read_dir(&path).map_err(unread)? {
            let entry = entry.map_err(unread)?;
            let name = below.join(entry.file_name());
            let kind = entry.file_type().map_err(unread)?;
            if kind.is_dir() {
                self.list(&name)?;
            } else if kind.is_file() {
                self.files.insert(name);
            } else {
                self.others.insert(name);
            }
        }
        Ok(())
    }

    pub fn path_of(&self, file: impl AsRef<Path>) -> PathBuf {
        self.path.join(file)
    }

    fn bytes(&self, file: &Path) -> Result<Vec<u8>, FolderError> {
        let path = self.path_of(file);
        fs::read(&path).map_err(|source| FolderError::Unread { path, source })
    }
}

/// What a file of the old folder becomes.
enum Becomes {
    /// The old store: the signpost and the new store in its place.
    Store,
    /// The list of a project's checkouts, each with the scope it is of.
    Checkouts,
    /// What the anchors of a project were resolved to, by the ids they had. fwd makes it anew.
    Nothing,
    TheSame,
}

fn becomes(file: &Path) -> Becomes {
    let parts: Vec<_> = file.iter().map(|part| part.to_string_lossy()).collect();
    match &parts[..] {
        [store] if store == OLD_STORE => Becomes::Store,
        [projects, _, name] if projects == "projects" && name == "checkouts.json" => Becomes::Checkouts,
        [projects, _, name] if projects == "projects" && name == "anchors.sqlite" => Becomes::Nothing,
        _ => Becomes::TheSame,
    }
}

/// Checks every file of the two folders but the stores themselves. `ids` is missing where the stores were not
/// compared; then nothing can be said of the ids that a list of checkouts holds.
pub fn check(
    old: &DataFolder,
    new: &DataFolder,
    ids: Option<&JsonIds<'_>>,
    findings: &mut Findings,
) -> Result<(), FolderError> {
    for (folder, side) in [(old, Side::Old), (new, Side::New)] {
        for other in &folder.others {
            findings.in_folder(Check::NeitherFileNorFolder, side, other);
        }
    }
    let mut unexpected: BTreeSet<&PathBuf> = new.files.iter().collect();
    for name in [OLD_STORE, NEW_STORE] {
        unexpected.remove(&PathBuf::from(name));
    }
    check_signpost(new, findings)?;
    for file in &old.files {
        let becomes = becomes(file);
        if matches!(becomes, Becomes::Store | Becomes::Nothing) {
            continue;
        }
        if !unexpected.remove(file) {
            findings.in_folder(Check::FileMissing, Side::Old, file);
            continue;
        }
        let (old, new) = (old.bytes(file)?, new.bytes(file)?);
        match becomes {
            Becomes::Checkouts => check_checkouts(file, &old, &new, ids, findings),
            _ if old != new => findings.in_folder(Check::FileDiffers, Side::New, file),
            _ => {}
        }
    }
    for file in unexpected {
        findings.in_folder(Check::FileAdded, Side::New, file);
    }
    Ok(())
}

fn check_signpost(new: &DataFolder, findings: &mut Findings) -> Result<(), FolderError> {
    let file = Path::new(OLD_STORE);
    if !new.files.contains(file) || !new.bytes(file)?.starts_with(SIGNPOST) {
        findings.in_folder(Check::SignpostMissing, Side::New, file);
    }
    Ok(())
}

fn check_checkouts(file: &Path, old: &[u8], new: &[u8], ids: Option<&JsonIds<'_>>, findings: &mut Findings) {
    let parsed = |bytes| serde_json::from_slice::<Json>(bytes).ok();
    let (old, new) = match (parsed(old), parsed(new)) {
        (Some(old), Some(new)) => (old, new),
        (old, _) => {
            let side = if old.is_none() { Side::Old } else { Side::New };
            return findings.in_folder(Check::CheckoutsNotJson, side, file);
        }
    };
    let faults = ids.map(|ids| ids.faults(&old, Some(&new))).unwrap_or_default();
    for check in faults {
        findings.in_folder(check, Side::New, file);
    }
}

#[cfg(test)]
mod tests;
