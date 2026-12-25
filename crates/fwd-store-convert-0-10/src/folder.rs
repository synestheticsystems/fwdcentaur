//! The data folder that is converted, which is only read, and the folders a run makes beside it.

mod staging;

use std::ffi::OsStr;
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

pub use self::staging::Staging;
use crate::carry::c8df01cc::store::{open_immutable, SIDECARS};

/// The store of a folder fwd wrote before Ankurah 0.10. A folder that was carried over holds a text
/// file of this name, which tells an older build that the store is elsewhere.
const OLD_STORE: &str = "store.sqlite";
/// The store of a folder that fwd writes since.
pub const NEW_STORE: &str = "store-0.10.sqlite";

/// What the first bytes of every SQLite database are.
const SQLITE_HEADER: &[u8; 16] = b"SQLite format 3\0";

#[derive(Debug, thiserror::Error)]
pub enum FolderError {
    #[error("{0} has no projects.toml, so it is not a fwd data folder")]
    NotDataFolder(PathBuf),
    #[error("{0} is not there, so the folder holds no store to convert")]
    NoStore(PathBuf),
    #[error("{0} is not a database, so the folder holds no store of the former format")]
    NoDatabase(PathBuf),
    #[error("{old} and {new} are both there, and which of the two holds the folder's records is not for a conversion to choose")]
    BothStores { old: PathBuf, new: PathBuf },
    #[error("{0} is beside a database: a daemon is serving the folder, or the last process to open that database did not close it; stop the daemon (`fwd daemon stop`) and run again")]
    Busy(PathBuf),
    #[error("{0} is a project's own store, from before fwd kept one store for every project: fwd's source holds the tool that moves such a store, with its README, at commit bf9443ec")]
    ProjectStore(PathBuf),
    #[error("{0} is an Ankurah store beside the folder's own, which this conversion does not carry")]
    StrayStore(PathBuf),
    #[error("{0} is neither a file nor a folder")]
    Special(PathBuf),
    #[error("{0} already exists")]
    Exists(PathBuf),
    #[error("{made} is {relation} {other}")]
    Overlap { made: PathBuf, relation: &'static str, other: PathBuf },
    #[error("{path}: {error}")]
    Io { path: PathBuf, error: std::io::Error },
    #[error("reading {path}: {error}")]
    Sqlite { path: PathBuf, error: rusqlite::Error },
}

/// A data folder that holds a store of the former format and that nothing was serving when it was
/// looked at. That is no lock: whoever runs a conversion keeps the daemon stopped.
#[derive(Debug)]
pub struct DataFolder {
    path: PathBuf,
}

impl DataFolder {
    pub fn open(path: &Path) -> Result<Self, FolderError> {
        if !path.join("projects.toml").is_file() {
            return Err(FolderError::NotDataFolder(path.to_owned()));
        }
        let folder = Self { path: fs::canonicalize(path).map_err(io(path))? };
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
        folder.check(&folder.path)?;
        Ok(folder)
    }

    pub fn store(&self) -> PathBuf {
        self.path.join(OLD_STORE)
    }

    /// Looks at everything in `inside`, a folder of this one or itself.
    fn check(&self, inside: &Path) -> Result<(), FolderError> {
        let mut entries =
            fs::read_dir(inside).map_err(io(inside))?.collect::<Result<Vec<_>, _>>().map_err(io(inside))?;
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let path = entry.path();
            let kind = entry.file_type().map_err(io(&path))?;
            if kind.is_dir() {
                self.check(&path)?;
            } else if !kind.is_file() {
                return Err(FolderError::Special(path));
            } else if SIDECARS.iter().any(|suffix| entry.file_name().to_string_lossy().ends_with(suffix)) {
                return Err(FolderError::Busy(path));
            } else if self.is_project_store(&path) {
                return Err(FolderError::ProjectStore(path));
            } else if path != self.store() && is_ankurah_store(&path)? {
                return Err(FolderError::StrayStore(path));
            }
        }
        Ok(())
    }

    /// Whether `path` is `projects/<project>/project.sqlite`.
    fn is_project_store(&self, path: &Path) -> bool {
        let inside: Vec<Component> = path.strip_prefix(&self.path).unwrap_or(path).components().collect();
        matches!(inside.as_slice(), [Component::Normal(projects), _, Component::Normal(file)]
            if *projects == OsStr::new("projects") && *file == OsStr::new("project.sqlite"))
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
        let made = fs::canonicalize(parent).map_err(io(parent))?.join(name);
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

/// Whether anything has this name, a link that leads nowhere included.
fn is_there(path: &Path) -> Result<bool, FolderError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(io(path)(error)),
    }
}

fn is_database(path: &Path) -> Result<bool, FolderError> {
    let mut header = Vec::new();
    let file = fs::File::open(path).map_err(io(path))?;
    file.take(SQLITE_HEADER.len() as u64).read_to_end(&mut header).map_err(io(path))?;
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

pub(crate) fn io(path: &Path) -> impl Fn(std::io::Error) -> FolderError + '_ {
    move |error| FolderError::Io { path: path.to_owned(), error }
}

#[cfg(test)]
mod tests;
