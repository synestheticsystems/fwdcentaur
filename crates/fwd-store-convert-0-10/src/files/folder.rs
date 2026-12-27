//! The data folder that is converted, which is only read, and the folders a run makes beside it.

mod carried;
mod entries;
mod temporary;

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

use serde::Deserialize;

pub use self::carried::STORE_SIGNPOST;
use self::entries::Entries;
pub use self::temporary::TemporaryFolder;
use crate::files::sqlite::{database_beside, open_immutable};
use crate::files::{is_there, sha256_of, FileError};
use crate::stop::Stopped;

/// The store of a folder fwd wrote before Ankurah 0.10. A folder that was carried over holds a text
/// file of this name, which tells an older build that the store is elsewhere.
pub const OLD_STORE: &str = "store.sqlite";
/// The store of a folder that fwd writes since.
pub const NEW_STORE: &str = "store-0.10.sqlite";
/// The projects that the machine knows.
const INDEX: &str = "projects.toml";
/// The daemon's settings: whether the network reaches it, and the port that it takes again.
const DAEMON_SETTINGS: &str = "daemon.toml";
/// In the folder of a project: the checkouts of it on the machine, and the cache of its anchors.
const CHECKOUTS: &str = "checkouts.json";
const ANCHORS: &str = "anchors.sqlite";

/// What the first bytes of every SQLite database are.
const SQLITE_HEADER: &[u8; 16] = b"SQLite format 3\0";

#[derive(Debug, thiserror::Error)]
pub enum FolderError {
    #[error(transparent)]
    Stopped(#[from] Stopped),
    #[error("{0} has no projects.toml, so it is not a fwd data folder")]
    NotDataFolder(PathBuf),
    #[error("{0} is not there, so the folder holds no store to convert")]
    NoStore(PathBuf),
    #[error("{0} is not a database, so the folder holds no store of the former format")]
    NoDatabase(PathBuf),
    #[error("{old} and {new} are both there, and which of the two holds the folder's records is not for a conversion to choose")]
    BothStores { old: PathBuf, new: PathBuf },
    #[error("{0} is beside a database, by its name: a daemon is serving the folder, or the last process to open that database did not close it; stop the daemon (`fwd daemon stop`) and run again")]
    Busy(PathBuf),
    #[error("{0} is a project's own store, from before fwd kept one store for every project: fwd's source holds the tool that moves such a store, with its README, at commit bf9443ec")]
    ProjectStore(PathBuf),
    #[error("{0} is an Ankurah store beside the folder's own, which this conversion does not carry")]
    StrayStore(PathBuf),
    #[error("{0} is neither a file nor a folder")]
    Special(PathBuf),
    #[error("{path}: {error}")]
    Index { path: PathBuf, error: Box<toml::de::Error> },
    #[error("{0} is not as it was when the run began: something writes into the folder")]
    Changed(PathBuf),
    #[error("{path} is left behind, and can be removed: {error}")]
    LeftBehind { path: PathBuf, error: io::Error },
    #[error("{0} already exists")]
    Exists(PathBuf),
    #[error("{made} is {relation} {other}")]
    Overlap { made: PathBuf, relation: &'static str, other: PathBuf },
    #[error(transparent)]
    File(#[from] FileError),
    #[error("reading {path}: {error}")]
    Sqlite { path: PathBuf, error: rusqlite::Error },
}

/// A data folder that holds a store of the former format and that nothing was serving when it was
/// looked at. That is no lock: whoever runs a conversion keeps the daemon stopped.
#[derive(Debug)]
pub struct DataFolder {
    path: PathBuf,
}

/// The SHA-256 of every file in a data folder, by its path from there.
#[derive(Debug, PartialEq, Eq)]
pub struct Checksums(BTreeMap<PathBuf, String>);

impl Checksums {
    pub fn of_the_store(&self) -> &str {
        &self.0[Path::new(OLD_STORE)]
    }
}

impl DataFolder {
    pub fn open(path: &Path) -> Result<Self, FolderError> {
        if !path.join(INDEX).is_file() {
            return Err(FolderError::NotDataFolder(path.to_owned()));
        }
        let folder = Self { path: fs::canonicalize(path).map_err(FileError::at(path))? };
        let (old, new) = (folder.store(), folder.path.join(NEW_STORE));
        if !old.is_file() {
            return Err(FolderError::NoStore(old));
        }
        if !is_database(&old)? {
            return Err(FolderError::NoDatabase(old));
        }
        if is_there(&new)? {
            return Err(FolderError::BothStores { old, new });
        }
        folder.check()?;
        Ok(folder)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn store(&self) -> PathBuf {
        self.path.join(OLD_STORE)
    }

    /// The ids of the projects that the folder's index lists.
    pub fn projects(&self) -> Result<Vec<String>, FolderError> {
        #[derive(Deserialize)]
        struct Index {
            #[serde(default)]
            project: Vec<Project>,
        }
        #[derive(Deserialize)]
        struct Project {
            id: String,
        }
        let path = self.path.join(INDEX);
        let index = fs::read_to_string(&path).map_err(FileError::at(&path))?;
        let index: Index = toml::from_str(&index).map_err(|error| FolderError::Index { path, error: error.into() })?;
        Ok(index.project.into_iter().map(|project| project.id).collect())
    }

    /// The text of each project's checkouts, by the path of its file from the folder.
    pub fn checkouts(&self) -> Result<BTreeMap<PathBuf, String>, FolderError> {
        let files = Entries::of(&self.path)?.files.into_iter().filter(|file| is_of_a_project(file, CHECKOUTS));
        let read = |file: PathBuf| {
            let path = self.path.join(&file);
            Ok((file, fs::read_to_string(&path).map_err(FileError::at(&path))?))
        };
        files.map(read).collect()
    }

    pub fn checksums(&self) -> Result<Checksums, FolderError> {
        let sum = |file: PathBuf| {
            let sum = sha256_of(&self.path.join(&file))?;
            Ok((file, sum))
        };
        Entries::of(&self.path)?.files.into_iter().map(sum).collect::<Result<_, _>>().map(Checksums)
    }

    /// Looks at the folder once more: nothing has a database of it open, and every file is as it was when it
    /// had the checksums `before`, with none more and none fewer. A store alone does not tell, since what was
    /// just written into it can stand in a file beside it.
    pub fn require_unchanged(&self, before: &Checksums) -> Result<(), FolderError> {
        self.require_same(before, || self.checksums())
    }

    /// That look, with what `read_again` gives for the checksums that the files have now. The folder is looked
    /// through before they are read, since a daemon that serves it is a reason to end before a large store is read;
    /// and after, since reading them takes a while, in which one can have begun to write. That goes by the names
    /// alone: what is written into a file after it was read, with no new name beside it, is not seen.
    fn require_same(
        &self,
        before: &Checksums,
        read_again: impl FnOnce() -> Result<Checksums, FolderError>,
    ) -> Result<(), FolderError> {
        self.check()?;
        let now = read_again()?;
        let there = self.check()?;
        let is_as_it_was =
            |file: &PathBuf| there.contains(file) && before.0.get(file).is_some_and(|sum| now.0.get(file) == Some(sum));
        match before.0.keys().chain(now.0.keys()).chain(&there).find(|file| !is_as_it_was(file)) {
            Some(file) => Err(FolderError::Changed(self.path.join(file))),
            None => Ok(()),
        }
    }

    /// Requires that nothing has a database of the folder open and that its store is the only one in it. Gives
    /// the files that are there.
    fn check(&self) -> Result<BTreeSet<PathBuf>, FolderError> {
        let files = Entries::of(&self.path)?.files;
        for file in &files {
            let path = self.path.join(file);
            if let Some(database) = database_beside(file) {
                // A command that was ended while it worked on a cache leaves these, and no daemon folds them in.
                // Nothing is lost with them, since they are not carried.
                if !is_of_a_project(&database, ANCHORS) {
                    return Err(FolderError::Busy(path));
                }
            } else if is_of_a_project(file, "project.sqlite") {
                return Err(FolderError::ProjectStore(path));
            } else if path != self.store() && is_ankurah_store(&path)? {
                return Err(FolderError::StrayStore(path));
            }
        }
        Ok(files.into_iter().collect())
    }

    /// The path of a folder that a run is to make: it is not there yet, and lies neither inside nor
    /// around this folder or one of `others`, which the run makes too. Links on the way to it are
    /// followed, so none can hide that.
    pub fn new_beside(&self, made: &Path, others: &[&Path]) -> Result<PathBuf, FolderError> {
        let (Some(parent), Some(name)) = (made.parent(), made.file_name()) else {
            // A path that ends in no name is the root, or one that goes through a folder and back.
            return Err(FolderError::Exists(made.to_owned()));
        };
        let parent = if parent.as_os_str().is_empty() { Path::new(".") } else { parent };
        let made = fs::canonicalize(parent).map_err(FileError::at(parent))?.join(name);
        for other in std::iter::once(self.path.as_path()).chain(others.iter().copied()) {
            let relation = match (made.starts_with(other), other.starts_with(&made)) {
                (true, true) => "the same folder as",
                (true, false) => "inside",
                (false, true) => "around",
                (false, false) => continue,
            };
            return Err(FolderError::Overlap { made, relation, other: other.to_owned() });
        }
        if is_there(&made)? {
            return Err(FolderError::Exists(made));
        }
        Ok(made)
    }
}

/// Whether `file`, a path from a data folder, is `projects/<project>/<name>`. The index is not asked for the
/// project: one that was taken out of it leaves its folder.
fn is_of_a_project(file: &Path, name: &str) -> bool {
    let steps: Vec<Component> = file.components().collect();
    matches!(steps.as_slice(), [Component::Normal(projects), Component::Normal(project), Component::Normal(last)]
        if *projects == OsStr::new("projects") && is_uuid(project) && *last == OsStr::new(name))
}

/// Whether `name` has the form of a UUID, by which fwd calls the folder of a project.
fn is_uuid(name: &OsStr) -> bool {
    let Some(name) = name.to_str() else { return false };
    name.split('-').map(str::len).eq([8, 4, 4, 4, 12])
        && name.bytes().all(|byte| byte == b'-' || byte.is_ascii_hexdigit())
}

fn is_database(path: &Path) -> Result<bool, FolderError> {
    let mut header = Vec::new();
    let file = fs::File::open(path).map_err(FileError::at(path))?;
    file.take(SQLITE_HEADER.len() as u64).read_to_end(&mut header).map_err(FileError::at(path))?;
    Ok(header == SQLITE_HEADER)
}

fn is_ankurah_store(path: &Path) -> Result<bool, FolderError> {
    let sqlite = |error| FolderError::Sqlite { path: path.to_owned(), error };
    if !is_database(path)? {
        return Ok(false);
    }
    const EVENTS: &str = "SELECT count(*) > 0 FROM sqlite_master WHERE type = 'table' AND name = '_ankurah_event'";
    open_immutable(path).map_err(sqlite)?.query_row(EVENTS, [], |row| row.get(0)).map_err(sqlite)
}

#[cfg(test)]
mod tests;
