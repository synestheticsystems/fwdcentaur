//! The folder that a vector index is kept in: the right to it, whose it is, and what is emptied.
//!
//! In it lie the database's store, in a folder of its own, and a mark, a file whose name says that the folder is this
//! module's. No build keeps what an index holds from one opening to the next. So the mark is never read, and a folder that
//! has one is emptied whoever wrote it: a build that was cut short, or a newer one that lays things out in another way.
//! Nobody loses anything by it, and nobody else is to keep anything there. A folder that holds something and has no mark is refused before anything in it is changed,
//! since the caller may have named the wrong place, and nothing that fwd did not write is removed.
//!
//! The lock lies beside the folder and not in it, since the folder is emptied while the lock is held. It is fwd's own and
//! is taken before the database touches anything: the database reads and tidies its files before it takes a lock itself,
//! and two processes would then work on one store.

use crate::opening::OpeningError;
use fwd_core::daemon::try_lock;
use fwd_core::search_contract::modules::vector_index::NotGiven;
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

impl Folder {
    /// Takes the right to `folder`, and removes all that it holds but for its mark. That needs no room on the disk.
    pub fn emptied(folder: &Path) -> Result<Folder, OpeningError> {
        let lock = locked(folder)?;
        let taken = Folder { path: folder.to_owned(), _lock: lock };
        let not_its_own = || OpeningError::NotItsFolder(folder.to_owned());
        let holds = taken.holds().map_err(|cause| match cause.kind() {
            io::ErrorKind::NotADirectory => not_its_own(),
            _ => failed(folder, "could not be read", cause),
        })?;
        if !holds.is_empty() && !holds.iter().any(is_the_mark) {
            return Err(not_its_own());
        }
        taken.empty(holds).map_err(|cause| failed(folder, "could not be emptied", cause))?;
        Ok(taken)
    }

    /// Has the folder carry its mark, and makes it where it is not there. Nothing else may be written to it before the mark
    /// is on the disk: without it the next opening would refuse the folder.
    pub fn marked(self) -> Result<Folder, OpeningError> {
        let mark = || {
            fs::create_dir_all(&self.path)?;
            let mut mark = File::create(self.path.join(MARK))?;
            mark.write_all(MARK_SAYS.as_bytes())?;
            mark.sync_all()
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

    fn holds(&self) -> io::Result<Vec<DirEntry>> {
        match fs::read_dir(&self.path) {
            Err(cause) if cause.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
            entries => entries?.collect(),
        }
    }

    /// Removes all that the folder `holds` but for its mark, by which the next opening goes on where this one is cut
    /// short. It is emptied where it lies: a part of an index is worth as little as the whole, so none is kept whole.
    fn empty(&self, holds: Vec<DirEntry>) -> io::Result<()> {
        for entry in holds.into_iter().filter(|entry| !is_the_mark(entry)) {
            if entry.file_type()?.is_dir() {
                remove_folder(&entry.path())?;
            } else {
                fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }
}

/// Removes a folder with all that it holds.
///
/// The folder itself is asked for first, though it holds something. Where this process has no right to change the folder
/// around it that is refused, and all of it stays. To remove what it holds first would remove it in vain.
fn remove_folder(folder: &Path) -> io::Result<()> {
    match fs::remove_dir(folder) {
        Err(cause) if cause.kind() == io::ErrorKind::DirectoryNotEmpty => fs::remove_dir_all(folder),
        removed => removed,
    }
}

fn is_the_mark(entry: &DirEntry) -> bool {
    entry.file_name() == MARK && entry.file_type().is_ok_and(|entry| entry.is_file())
}

/// Takes the lock of `folder`, `<folder>.lock` beside it.
fn locked(folder: &Path) -> Result<File, OpeningError> {
    let name = folder.file_name().ok_or_else(|| OpeningError::NamesNoFolder(folder.to_owned()))?;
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
mod tests {
    use super::*;
    use crate::made_up::everything_in;
    use crate::opening::WhoseDoing;
    use std::collections::BTreeMap;
    use std::error::Error;

    fn taken(folder: &Path) -> Result<Folder, OpeningError> {
        Folder::emptied(folder)?.marked()
    }

    /// Whether a folder holds its mark and nothing else, not even an empty folder.
    fn is_marked_and_empty(folder: &Path) -> io::Result<bool> {
        let mark = BTreeMap::from([(folder.join(MARK), MARK_SAYS.as_bytes().to_owned())]);
        Ok(everything_in(folder)? == mark && fs::read_dir(folder)?.count() == 1)
    }

    #[test]
    fn a_folder_that_is_not_there_or_is_empty_is_taken_and_marked() -> Result<(), Box<dyn Error>> {
        let place = tempfile::tempdir()?;
        let empty = place.path().join("empty");
        fs::create_dir(&empty)?;
        for path in [empty, place.path().join("not/there/yet")] {
            let folder = taken(&path)?;
            assert!(is_marked_and_empty(&path)?);
            assert_eq!(folder.path(), path);
        }
        Ok(())
    }

    #[test]
    fn a_folder_with_its_mark_is_emptied_of_all_else_whatever_the_mark_says() -> Result<(), Box<dyn Error>> {
        let cut_short = &MARK_SAYS.as_bytes()[..10];
        for mark in [MARK_SAYS.as_bytes(), cut_short, b"", &[0xff, 0xfe, 0x00], b"layout 2\nsomething new\n"] {
            let place = tempfile::tempdir()?;
            let path = place.path().join("index");
            drop(taken(&path)?);
            fs::write(path.join(MARK), mark)?;
            // The store, and what only a newer build would know.
            for folder in [STORE, "newer"] {
                fs::create_dir_all(path.join(folder).join("deeper"))?;
                fs::write(path.join(folder).join("deeper/a file"), "of an earlier run")?;
            }
            fs::write(path.join("another file"), "of a newer build")?;
            taken(&path)?;
            assert!(is_marked_and_empty(&path)?, "{:?}", everything_in(&path)?);
        }
        Ok(())
    }

    /// Which of its entries a folder gives first is the system's to say, so what stops the emptying has one name after
    /// another.
    #[cfg(unix)]
    #[test]
    fn an_emptying_that_stops_half_way_leaves_the_mark_by_which_the_next_goes_on() -> Result<(), Box<dyn Error>> {
        use std::os::unix::fs::PermissionsExt;
        for stops_it in ["a", "b", "c", "d", "e", "f", "g", "h"] {
            let place = tempfile::tempdir()?;
            let path = place.path().join("index");
            drop(taken(&path)?);
            fs::create_dir(path.join(STORE))?;
            fs::write(path.join("a file"), "of an earlier run")?;
            let stops_it = path.join(stops_it);
            fs::create_dir(&stops_it)?;
            fs::write(stops_it.join("stays"), "since its folder cannot be changed")?;
            fs::set_permissions(&stops_it, fs::Permissions::from_mode(0o500))?;
            let stopped = taken(&path);
            fs::set_permissions(&stops_it, fs::Permissions::from_mode(0o700))?;
            assert!(matches!(stopped, Err(OpeningError::RefusedByTheSystem { .. })), "{stopped:?}");
            taken(&path)?;
            assert!(is_marked_and_empty(&path)?, "{:?}", everything_in(&path)?);
        }
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn of_a_link_in_its_folder_the_link_is_removed_and_not_what_it_leads_to() -> Result<(), Box<dyn Error>> {
        let place = tempfile::tempdir()?;
        let (path, theirs) = (place.path().join("index"), place.path().join("theirs"));
        fs::create_dir(&theirs)?;
        fs::write(theirs.join("a file"), "kept")?;
        drop(taken(&path)?);
        std::os::unix::fs::symlink(&theirs, path.join(STORE))?;
        taken(&path)?;
        assert!(is_marked_and_empty(&path)?);
        assert_eq!(fs::read_to_string(theirs.join("a file"))?, "kept");
        Ok(())
    }

    #[test]
    fn a_folder_that_holds_something_and_has_no_mark_is_refused_and_every_byte_stays() -> Result<(), Box<dyn Error>> {
        type Puts = fn(&Path) -> io::Result<()>;
        let held: [Puts; 4] = [
            |folder| fs::write(folder.join("a file"), "kept"),
            // What an opening that went on would empty.
            |folder| fs::create_dir(folder.join(STORE)).and_then(|()| fs::write(folder.join("store/theirs"), "kept")),
            |folder| fs::write(folder.join("mark"), MARK_SAYS),
            // No file, and so not the mark.
            |folder| fs::create_dir(folder.join(MARK)).and_then(|()| fs::write(folder.join(MARK).join("a"), "kept")),
        ];
        for put in held {
            let place = tempfile::tempdir()?;
            let folder = place.path().join("folder");
            fs::create_dir(&folder)?;
            put(&folder)?;
            let before = everything_in(&folder)?;
            let refused = taken(&folder);
            assert!(matches!(&refused, Err(OpeningError::NotItsFolder(path)) if *path == folder), "{refused:?}");
            assert_eq!(everything_in(&folder)?, before);
        }
        Ok(())
    }

    #[test]
    fn a_folder_is_taken_once_at_a_time_and_a_refusal_leaves_it_as_it_is() -> Result<(), Box<dyn Error>> {
        let place = tempfile::tempdir()?;
        let path = place.path().join("index");
        let first = taken(&path)?;
        fs::create_dir(first.of_the_store())?;
        fs::write(first.of_the_store().join("a file"), "in use")?;
        let before = everything_in(&path)?;
        let refused = taken(&path);
        assert!(matches!(refused, Err(OpeningError::OpenElsewhere(_))), "{refused:?}");
        assert_eq!(everything_in(&path)?, before);
        drop(first);
        taken(&path)?;
        Ok(())
    }

    #[test]
    fn a_path_that_is_a_file_or_names_no_folder_is_the_callers_mistake() -> Result<(), Box<dyn Error>> {
        let place = tempfile::tempdir()?;
        let file = place.path().join("a file");
        fs::write(&file, "kept")?;
        let refused = taken(&file).err().ok_or("a file was taken for a folder")?;
        assert!(matches!(refused, OpeningError::NotItsFolder(_)), "{refused:?}");
        assert_eq!((refused.whose_doing(), fs::read_to_string(&file)?), (WhoseDoing::TheCallers, "kept".to_owned()));
        let refused = taken(&place.path().join("..")).err().ok_or("a path without a name was taken")?;
        assert!(matches!(refused, OpeningError::NamesNoFolder(_)), "{refused:?}");
        assert_eq!(refused.whose_doing(), WhoseDoing::TheCallers);
        Ok(())
    }

    #[test]
    fn what_keeps_the_folder_from_being_emptied_is_told_by_the_systems_number() {
        let number = io::Error::from_raw_os_error;
        for (cause, whose_doing, says) in [
            (number(28), WhoseDoing::TheSystems, "could not be emptied, since there is no room for it on the disk"),
            (number(30), WhoseDoing::TheSystems, "could not be emptied, since the system refused it"),
            (io::Error::other("nobody knows"), WhoseDoing::Unknown, "could not be emptied"),
        ] {
            let error = failed(Path::new("index"), "could not be emptied", cause);
            assert_eq!(
                (error.whose_doing(), error.to_string()),
                (whose_doing, format!("the vector index in index {says}"))
            );
        }
    }
}
