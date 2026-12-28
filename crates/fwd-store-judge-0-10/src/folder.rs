//! The data folder around a store: the file by which a build of fwd tells that the store moved, the lists of a
//! project's checkouts, which hold ids of records, and everything else, which is as it was; the folders in it, and
//! the permissions of all that. And whether the folder stayed as it was while it was judged.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use crate::comparison::JsonIds;
use crate::findings::{Check, Findings, Side};
use crate::raw_bytes::{json_text, sha256};
use crate::store::{FileError, SIDECARS};

mod listing;

use listing::{Kind, Listing};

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
    #[error("{0} was given other permissions while its folder was judged")]
    PermissionsChanged(PathBuf),
    #[error(transparent)]
    Store(#[from] FileError),
}

pub struct DataFolder {
    path: PathBuf,
    side: Side,
    listing: Listing,
    /// The SHA-256 of every file that is judged, as it was before the store was opened.
    sha256_by_file: BTreeMap<PathBuf, String>,
}

impl DataFolder {
    /// Lists the folder and takes the SHA-256 of its files. In an old folder those that become nothing are left out,
    /// since what they hold is in no judgement.
    pub fn read(path: &Path, side: Side) -> Result<Self, FolderError> {
        if !path.is_dir() {
            return Err(FolderError::Absent(path.to_owned()));
        }
        let listing = list(path, side)?;
        let store = store_in(path, side);
        if !store.is_file() {
            return Err(FileError::Absent(store).into());
        }
        // The store is judged also where a link leads to it, which is no file in the listing.
        let mut judged = BTreeSet::from([Path::new(store_name(side))]);
        judged.extend(listing.all(Kind::File).filter(|file| !is_left_out(file, side)));
        let mut sha256_by_file = BTreeMap::new();
        for file in judged {
            let path = path.join(file);
            let sha256 = sha256::of_file(&path).map_err(|source| FolderError::Unread { path, source })?;
            sha256_by_file.insert(file.to_owned(), sha256);
        }
        Ok(Self { path: path.to_owned(), side, listing, sha256_by_file })
    }

    fn check_files_unchanged(&self) -> Result<(), FolderError> {
        for (file, sha256) in &self.sha256_by_file {
            let path = self.path.join(file);
            match sha256::of_file(&path) {
                Ok(now) if now == *sha256 => {}
                Ok(_) => return Err(FolderError::Written(path)),
                Err(source) if source.kind() == io::ErrorKind::NotFound => return Err(FolderError::CameOrWent(path)),
                Err(source) => return Err(FolderError::Unread { path, source }),
            }
        }
        Ok(())
    }

    fn check_listing_unchanged(&self) -> Result<(), FolderError> {
        let now = list(&self.path, self.side)?;
        let Some(differs) = self.listing.first_that_differs(&now) else { return Ok(()) };
        let is_there_still = self.listing.get(differs).is_some_and(|was| now.has(was.kind, differs));
        let path = self.path.join(differs);
        Err(if is_there_still { FolderError::PermissionsChanged(path) } else { FolderError::CameOrWent(path) })
    }

    /// Where the folder's store is.
    pub fn store(&self) -> PathBuf {
        store_in(&self.path, self.side)
    }

    pub fn store_sha256(&self) -> &str {
        &self.sha256_by_file[Path::new(store_name(self.side))]
    }

    fn bytes(&self, file: &Path) -> Result<Vec<u8>, FolderError> {
        let path = self.path.join(file);
        fs::read(&path).map_err(|source| FolderError::Unread { path, source })
    }
}

/// Looks at both folders once more and refuses one that is not as it was. A store is read as a file that nobody
/// writes, so SQLite says nothing of one that is written all the same, and a judgement on it would vouch for a store
/// that nobody judged.
///
/// The listings of both come after the files of both: what is written to a store while the files of either folder are
/// read may be in a log beside it alone.
pub fn check_unchanged(old: &DataFolder, new: &DataFolder) -> Result<(), FolderError> {
    old.check_files_unchanged()?;
    new.check_files_unchanged()?;
    old.check_listing_unchanged()?;
    new.check_listing_unchanged()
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

/// Lists a folder of the side `side`. One in which a database was not closed is refused, since what stands beside the
/// database would be missed. In an old folder that is no loss where the file becomes nothing.
fn list(folder: &Path, side: Side) -> Result<Listing, FolderError> {
    let listing = Listing::of(folder)?;
    for file in listing.all(Kind::File) {
        let database = database_beside(file.as_os_str());
        let not_closed = database.is_some_and(|database| listing.has(Kind::File, Path::new(database)));
        if not_closed && !is_left_out(file, side) {
            return Err(FileError::NotClosed(folder.join(file)).into());
        }
    }
    Ok(listing)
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

/// Checks everything in the two folders but what is in the stores themselves. `ids` is missing where the stores were
/// not compared; then nothing can be said of the ids that a list of checkouts holds.
pub fn check(
    old: &DataFolder,
    new: &DataFolder,
    ids: Option<&JsonIds<'_>>,
    findings: &mut Findings,
) -> Result<(), FolderError> {
    for folder in [old, new] {
        for other in folder.listing.all(Kind::Other) {
            findings.in_folder(Check::NeitherFileNorFolder, folder.side, other);
        }
    }
    check_signpost(new, findings)?;
    check_files(old, new, ids, findings)?;
    check_folders(&old.listing, &new.listing, findings);
    check_permissions(&old.listing, &new.listing, findings);
    Ok(())
}

fn check_files(
    old: &DataFolder,
    new: &DataFolder,
    ids: Option<&JsonIds<'_>>,
    findings: &mut Findings,
) -> Result<(), FolderError> {
    let mut unexpected: BTreeSet<&Path> = new.listing.all(Kind::File).collect();
    for name in [OLD_STORE, NEW_STORE] {
        unexpected.remove(Path::new(name));
    }
    let mut not_carried = 0;
    for file in old.listing.all(Kind::File) {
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

/// Every folder is carried, also one that is empty or of which nothing is carried.
fn check_folders(old: &Listing, new: &Listing, findings: &mut Findings) {
    for folder in old.all(Kind::Folder).filter(|folder| !new.has(Kind::Folder, folder)) {
        findings.in_folder(Check::FolderMissing, Side::Old, folder);
    }
    for folder in new.all(Kind::Folder).filter(|folder| !old.has(Kind::Folder, folder)) {
        findings.in_folder(Check::FolderAdded, Side::New, folder);
    }
}

/// Only what stands in both folders, as the same kind of thing in each, is compared here: whether something may be
/// missing is asked of the files and of the folders. The two folders themselves are not compared: whoever makes the
/// new one may keep it closed to others until it has passed.
fn check_permissions(old: &Listing, new: &Listing, findings: &mut Findings) {
    // The signpost, the other thing that the old store becomes, has its name.
    let new_store = old.get(Path::new(OLD_STORE)).map(|old_store| (Path::new(NEW_STORE), old_store));
    for (path, was) in old.entries().chain(new_store) {
        if new.get(path).is_some_and(|is| is.kind == was.kind && is.mode != was.mode) {
            findings.in_folder(Check::PermissionsDiffer, Side::New, path);
        }
    }
}

fn check_signpost(new: &DataFolder, findings: &mut Findings) -> Result<(), FolderError> {
    let file = Path::new(OLD_STORE);
    if !new.listing.has(Kind::File, file) || !new.bytes(file)?.starts_with(SIGNPOST) {
        findings.in_folder(Check::SignpostMissing, Side::New, file);
    }
    Ok(())
}

fn check_checkouts(file: &Path, old: &[u8], new: &[u8], ids: Option<&JsonIds<'_>>, findings: &mut Findings) {
    let parsed = |bytes| json_text::read(bytes).ok();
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
