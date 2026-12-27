//! The data folder around a store: the file by which a build of fwd tells that the store moved, the lists of a
//! project's checkouts, which hold ids of records, and everything else, which is as it was. And whether the folder
//! stayed as it was while it was judged.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use serde_json::Value as Json;

use crate::comparison::JsonIds;
use crate::findings::{Check, Findings, Side};
use crate::sha256;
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
    #[error("{0} came or went while its folder was judged")]
    CameOrWent(PathBuf),
    #[error("{0} was written while its folder was judged")]
    Written(PathBuf),
    #[error(transparent)]
    Store(#[from] FileError),
}

pub struct DataFolder {
    path: PathBuf,
    side: Side,
    names: Names,
    /// Of every file that is read, as it was before the store was opened.
    sha256: BTreeMap<PathBuf, String>,
}

impl DataFolder {
    /// Lists the folder and takes the SHA-256 of its files. In an old folder those that become nothing are left out,
    /// since what they hold is in no judgement.
    pub fn read(path: &Path, side: Side) -> Result<Self, FolderError> {
        if !path.is_dir() {
            return Err(FolderError::Absent(path.to_owned()));
        }
        let names = Names::of(path, side)?;
        let store = store_in(path, side);
        if !store.is_file() {
            return Err(FileError::Absent(store).into());
        }
        let read = names.files.iter().map(PathBuf::as_path).filter(|file| !is_left_out(file, side));
        // The store is read also where a link leads to it, which `names` has among the others.
        let read: BTreeSet<&Path> = read.chain([Path::new(store_name(side))]).collect();
        let sha256 = read.into_iter().map(|file| {
            let path = path.join(file);
            let sha256 = sha256::of_file(&path).map_err(|source| FolderError::Unread { path, source })?;
            Ok((file.to_owned(), sha256))
        });
        let sha256 = sha256.collect::<Result<_, FolderError>>()?;
        Ok(Self { path: path.to_owned(), side, names, sha256 })
    }

    /// Reads the folder once more and refuses it where it is not as it was. A store is read as a file that nobody
    /// writes, so SQLite says nothing of one that is written all the same, and a judgement on it would vouch for a
    /// store that nobody judged.
    ///
    /// The names come last: what is written to a store while the files are read may be in a log beside it alone.
    pub fn check_unchanged(&self) -> Result<(), FolderError> {
        for (file, sha256) in &self.sha256 {
            let path = self.path.join(file);
            match sha256::of_file(&path) {
                Ok(now) if now == *sha256 => {}
                Ok(_) => return Err(FolderError::Written(path)),
                Err(source) if source.kind() == io::ErrorKind::NotFound => return Err(FolderError::CameOrWent(path)),
                Err(source) => return Err(FolderError::Unread { path, source }),
            }
        }
        match self.names.first_that_differs(&Names::of(&self.path, self.side)?) {
            Some(name) => Err(FolderError::CameOrWent(self.path.join(name))),
            None => Ok(()),
        }
    }

    /// Where the folder's store is.
    pub fn store(&self) -> PathBuf {
        store_in(&self.path, self.side)
    }

    pub fn store_sha256(&self) -> &str {
        &self.sha256[Path::new(store_name(self.side))]
    }

    fn bytes(&self, file: &Path) -> Result<Vec<u8>, FolderError> {
        let path = self.path.join(file);
        fs::read(&path).map_err(|source| FolderError::Unread { path, source })
    }
}

fn store_name(side: Side) -> &'static str {
    match side {
        Side::Old => OLD_STORE,
        Side::New => NEW_STORE,
    }
}

fn store_in(folder: &Path, side: Side) -> PathBuf {
    folder.join(store_name(side))
}

/// The name of the database that SQLite keeps a file of the name `name` beside; none where it is no such name.
fn database_beside(name: &OsStr) -> Option<&OsStr> {
    let database = |ending: &&str| name.as_bytes().strip_suffix(ending.as_bytes());
    SIDECARS.iter().find_map(database).map(OsStr::from_bytes)
}

/// What stands in a folder and in those below it, by the paths from there.
#[derive(Default)]
struct Names {
    files: BTreeSet<PathBuf>,
    /// What is neither a file nor a folder.
    others: BTreeSet<PathBuf>,
}

impl Names {
    /// A folder in which a database was not closed is refused, since what stands beside the database would be
    /// missed. In an old folder that is no loss where the file becomes nothing.
    fn of(folder: &Path, side: Side) -> Result<Self, FolderError> {
        let mut names = Self::default();
        names.add(folder, Path::new(""))?;
        for file in &names.files {
            let database = database_beside(file.as_os_str());
            let not_closed = database.is_some_and(|database| names.files.contains(Path::new(database)));
            if not_closed && !is_left_out(file, side) {
                return Err(FileError::NotClosed(folder.join(file)).into());
            }
        }
        Ok(names)
    }

    fn add(&mut self, folder: &Path, below: &Path) -> Result<(), FolderError> {
        let path = folder.join(below);
        let unread = |source| FolderError::Unread { path: path.clone(), source };
        for entry in fs::read_dir(&path).map_err(unread)? {
            let entry = entry.map_err(unread)?;
            let name = below.join(entry.file_name());
            let kind = entry.file_type().map_err(unread)?;
            if kind.is_dir() {
                self.add(folder, &name)?;
            } else if kind.is_file() {
                self.files.insert(name);
            } else {
                self.others.insert(name);
            }
        }
        Ok(())
    }

    /// The first name that stands in one of the two alone, or as another thing.
    fn first_that_differs<'a>(&'a self, other: &'a Self) -> Option<&'a PathBuf> {
        let mut differ = self.files.symmetric_difference(&other.files);
        differ.next().or_else(|| self.others.symmetric_difference(&other.others).next())
    }
}

/// What a file of the old folder becomes.
enum Becomes {
    /// The old store: the signpost and the new store in its place.
    Store,
    /// The list of a project's checkouts, each with the scope it is of.
    Checkouts,
    /// What the anchors of a project were resolved to, by the ids they had, and what SQLite keeps beside it. A
    /// command that is killed leaves that behind, with the database or without it. fwd makes the whole anew.
    Nothing,
    TheSame,
}

fn becomes(file: &Path) -> Becomes {
    let parts: Vec<&OsStr> = file.iter().collect();
    match parts[..] {
        [store] if store == OLD_STORE => Becomes::Store,
        [projects, project, name] if projects == "projects" && is_name_of_a_project(project) => {
            if name == "checkouts.json" {
                Becomes::Checkouts
            } else if database_beside(name).unwrap_or(name) == "anchors.sqlite" {
                Becomes::Nothing
            } else {
                Becomes::TheSame
            }
        }
        _ => Becomes::TheSame,
    }
}

/// Whether a folder below `projects/` is named as fwd names a project's, by its UUID. fwd makes nothing in any other,
/// so what stands there is somebody's own. The list of projects is not asked: one that was taken out of it leaves its
/// folder behind, with anchors by their old ids.
fn is_name_of_a_project(folder: &OsStr) -> bool {
    let groups = folder.as_bytes().split(|byte| *byte == b'-');
    groups.clone().map(<[u8]>::len).eq([8, 4, 4, 4, 12]) && groups.flatten().all(u8::is_ascii_hexdigit)
}

/// Whether what a file of the folder `side` holds has no part in the judgement.
fn is_left_out(file: &Path, side: Side) -> bool {
    side == Side::Old && matches!(becomes(file), Becomes::Nothing)
}

/// Checks every file of the two folders but the stores themselves. `ids` is missing where the stores were not
/// compared; then nothing can be said of the ids that a list of checkouts holds.
pub fn check(
    old: &DataFolder,
    new: &DataFolder,
    ids: Option<&JsonIds<'_>>,
    findings: &mut Findings,
) -> Result<(), FolderError> {
    for folder in [old, new] {
        for other in &folder.names.others {
            findings.in_folder(Check::NeitherFileNorFolder, folder.side, other);
        }
    }
    let mut unexpected: BTreeSet<&PathBuf> = new.names.files.iter().collect();
    for name in [OLD_STORE, NEW_STORE] {
        unexpected.remove(&PathBuf::from(name));
    }
    check_signpost(new, findings)?;
    let mut not_carried = 0;
    for file in &old.names.files {
        let becomes = becomes(file);
        match becomes {
            Becomes::Store => continue,
            Becomes::Nothing => {
                not_carried += 1;
                continue;
            }
            Becomes::Checkouts | Becomes::TheSame => {}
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
    findings.count("old files of anchors, which are not carried", not_carried);
    for file in unexpected {
        findings.in_folder(Check::FileAdded, Side::New, file);
    }
    Ok(())
}

fn check_signpost(new: &DataFolder, findings: &mut Findings) -> Result<(), FolderError> {
    let file = Path::new(OLD_STORE);
    if !new.names.files.contains(file) || !new.bytes(file)?.starts_with(SIGNPOST) {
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
