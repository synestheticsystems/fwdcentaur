//! The folder that a vector index is kept in: the right to it, whose it is, and what is emptied.
//!
//! In it lie the database's store, in a folder of its own, and a mark, a file whose name says that the folder is this
//! module's. No build keeps what an index holds from one opening to the next. So the mark is never read, and a folder
//! that has one is emptied whoever wrote it: a build that was cut short, or a newer one that lays things out in another
//! way. Nobody loses anything by it, and nobody else is to keep anything there. An empty folder is taken too, and gets
//! its mark before anything else is written to it. One that holds something and has no mark is refused before anything
//! in it is changed, since the caller may have named the wrong place, and nothing that fwd did not write is removed.
//!
//! A link is followed neither in the folder nor in its place. In its place it is refused: the lock is named after the
//! path, so a folder that two paths lead to would have two, and could be emptied while an index is open there. A link
//! to a folder above it does no harm, since the lock lies beneath that one too.
//!
//! The lock lies beside the folder and not in it, since the folder is emptied while the lock is held. It is fwd's own
//! and is taken before the database touches anything: the database reads and tidies its files before it takes a lock
//! itself, and two processes would then work on one store.

use crate::opening::OpeningError;
use fwd_core::daemon::try_lock;
use fwd_core::search_contract::modules::vector_index::NotGiven;
use std::ffi::OsStr;
use std::fs::{self, DirEntry, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// The file by which a folder is this module's. By its name alone the folder is emptied, so it is one that no other
/// program gives to a file.
const MARK: &str = "fwd-search-edge.mark";

/// What the mark says, to a person who finds it.
const MARK_SAYS: &str = "A vector index of fwd's. This folder is emptied each time it is opened, and filled again.\n";

const STORE: &str = "store";

/// A folder that this process alone may use for as long as this value lives.
#[derive(Debug)]
pub(crate) struct Folder {
    path: PathBuf,
    /// The operating system's lock on a file. It goes with the value, and with the process whatever ends that.
    _lock: File,
}

/// What stands at a folder's path.
enum Stands {
    /// No folder, or one that holds nothing.
    Nothing,
    AnIndexsFolder,
    /// A folder that holds something and has no mark, a file, or a link, whatever that leads to.
    SomethingElse,
}

impl Folder {
    /// Takes the right to `folder`, and removes all that it holds but for its mark. That needs no room on the disk
    /// where its lock file and the folder above it stand already, as they do after any earlier opening.
    pub fn emptied(folder: &Path) -> Result<Folder, OpeningError> {
        let name = folder.file_name().ok_or_else(|| OpeningError::NamesNoFolder(folder.to_owned()))?;
        // Without a slash at its end, by which the system would follow a link.
        let folder = &folder.with_file_name(name);
        let taken = Folder { path: folder.to_owned(), _lock: locked(folder, name)? };
        match taken.what_stands_there().map_err(|cause| failed(folder, "could not be read", cause))? {
            Stands::Nothing => {}
            Stands::AnIndexsFolder => {
                taken.empty().map_err(|cause| failed(folder, "could not be emptied", cause))?;
            }
            Stands::SomethingElse => return Err(OpeningError::NotItsFolder(folder.to_owned())),
        }
        Ok(taken)
    }

    /// Has the folder carry its mark on the disk, and makes either where it is not there. Nothing else may be written
    /// to it before: a folder that holds something and lost its mark with the power would be refused from then on.
    pub fn marked(self) -> Result<Folder, OpeningError> {
        let mark = || {
            fs::create_dir_all(&self.path)?;
            match File::create_new(self.path.join(MARK)) {
                Ok(mut mark) => {
                    mark.write_all(MARK_SAYS.as_bytes())?;
                    mark.sync_all()?;
                }
                // It is known by its name alone, so one that stands is left as it is.
                Err(cause) if cause.kind() == io::ErrorKind::AlreadyExists => {}
                Err(cause) => return Err(cause),
            }
            // The file's name is on the disk only once the folder is. An opening that was cut short may have left a
            // mark whose folder is not.
            File::open(&self.path)?.sync_all()
        };
        mark().map_err(|cause| failed(&self.path, "could not be given its mark", cause))?;
        Ok(self)
    }

    /// The folder as its caller named it.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Where the database's store lies.
    pub fn of_the_store(&self) -> PathBuf {
        self.path.join(STORE)
    }

    /// An error of the system here is an error, and never said to be a folder without its mark.
    fn what_stands_there(&self) -> io::Result<Stands> {
        // This follows no link, so one is no folder here.
        let there = match fs::symlink_metadata(&self.path) {
            Err(cause) if cause.kind() == io::ErrorKind::NotFound => return Ok(Stands::Nothing),
            there => there?,
        };
        if !there.is_dir() {
            return Ok(Stands::SomethingElse);
        }
        let mut stands = Stands::Nothing;
        for entry in fs::read_dir(&self.path)? {
            if is_the_mark(&entry?)? {
                return Ok(Stands::AnIndexsFolder);
            }
            stands = Stands::SomethingElse;
        }
        Ok(stands)
    }

    /// Removes all that the folder holds but for its mark, by which the next opening goes on where this one is cut
    /// short.
    fn empty(&self) -> io::Result<()> {
        let holds = fs::read_dir(&self.path)?.collect::<io::Result<Vec<_>>>()?;
        for entry in holds {
            if is_the_mark(&entry)? {
                continue;
            }
            if entry.file_type()?.is_dir() {
                remove_folder(&entry.path())?;
            } else {
                fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }
}

/// Whether this is the mark: a file, and no link to one, whose name is the mark's to the letter. A path would find one
/// in other letters too, on a disk that takes `A` and `a` for the same, and the folder would be emptied by somebody's
/// file.
fn is_the_mark(entry: &DirEntry) -> io::Result<bool> {
    Ok(entry.file_name() == MARK && entry.file_type()?.is_file())
}

/// Removes a folder with all that it holds.
///
/// The folder itself is asked for first, though it holds something. Where this process has no right to change the
/// folder around it that is refused, and all of it stays. To remove what it holds first would remove it in vain.
fn remove_folder(folder: &Path) -> io::Result<()> {
    match fs::remove_dir(folder) {
        Err(cause) if cause.kind() == io::ErrorKind::DirectoryNotEmpty => fs::remove_dir_all(folder),
        removed => removed,
    }
}

/// Takes the lock of `folder`, which is called `name`: `<folder>.lock` beside it.
fn locked(folder: &Path, name: &OsStr) -> Result<File, OpeningError> {
    let mut lock = name.to_owned();
    lock.push(".lock");
    let lock = folder.with_file_name(lock);
    let take = || {
        if let Some(parent) = folder.parent() {
            fs::create_dir_all(parent)?;
        }
        try_lock(&lock).map_err(|error| error.downcast().unwrap_or_else(io::Error::other))
    };
    let held = take().map_err(|cause| failed(folder, "could not be locked", cause))?;
    held.ok_or_else(|| OpeningError::OpenElsewhere(folder.to_owned()))
}

/// The error of an opening that did not get as far as the database.
fn failed(folder: &Path, could_not: &str, cause: io::Error) -> OpeningError {
    let what = format!("the vector index in {} {could_not}", folder.display());
    OpeningError::of(NotGiven::by(&cause), what, cause)
}

#[cfg(test)]
mod tests;
