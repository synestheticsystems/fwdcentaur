//! The folder that a vector index is kept in: the right to it, whose it is, and what is emptied.
//!
//! In it lie the database's store, in a folder of its own, and a mark, a file whose name says that the folder is this
//! module's. No build keeps what an index holds from one opening to the next. So the mark is never read, and a folder that
//! has one is emptied whoever wrote it: a build that was cut short, or a newer one that lays things out in another way.
//! Nobody loses anything by it, and nobody else is to keep anything there. An empty folder is taken too, and gets its mark
//! before anything else is written to it. One that holds something and has no mark is refused before anything in it is
//! changed, since the caller may have named the wrong place, and nothing that fwd did not write is removed.
//!
//! A link is followed neither in the folder nor in its place. In its place it is refused: the lock is named after the
//! path, so a folder that two paths lead to would have two, and could be emptied while an index is open there. A link to a
//! folder above it does no harm, since the lock lies beneath that one too.
//!
//! The lock lies beside the folder and not in it, since the folder is emptied while the lock is held. It is fwd's own and
//! is taken before the database touches anything: the database reads and tidies its files before it takes a lock itself,
//! and two processes would then work on one store.

use crate::opening::OpeningError;
use fwd_core::daemon::try_lock;
use fwd_core::search_contract::modules::vector_index::NotGiven;
use std::ffi::OsStr;
use std::fs::{self, File, Metadata};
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
    /// Takes the right to `folder`, and removes all that it holds but for its mark. That needs no room on the disk.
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

    /// Has the folder carry its mark on the disk, and makes either where it is not there. Nothing else may be written to
    /// it before: a folder that holds something and lost its mark with the power would be refused from then on.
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
            // The file's name is on the disk only once the folder is. An opening that was cut short may have left a mark
            // whose folder is not.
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
        // Neither look follows a link, so one is no folder and no mark here.
        let Some(there) = unless_it_is_gone(fs::symlink_metadata(&self.path))? else { return Ok(Stands::Nothing) };
        if !there.is_dir() {
            return Ok(Stands::SomethingElse);
        }
        if unless_it_is_gone(fs::symlink_metadata(self.path.join(MARK)))?.is_some_and(|mark| mark.is_file()) {
            return Ok(Stands::AnIndexsFolder);
        }
        let holds_something = fs::read_dir(&self.path)?.next().transpose()?.is_some();
        Ok(if holds_something { Stands::SomethingElse } else { Stands::Nothing })
    }

    /// Removes all that the folder holds but for its mark, by which the next opening goes on where this one is cut short.
    fn empty(&self) -> io::Result<()> {
        let holds = fs::read_dir(&self.path)?.collect::<io::Result<Vec<_>>>()?;
        for entry in holds.into_iter().filter(|entry| entry.file_name() != MARK) {
            if entry.file_type()?.is_dir() {
                remove_folder(&entry.path())?;
            } else {
                fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }
}

fn unless_it_is_gone(there: io::Result<Metadata>) -> io::Result<Option<Metadata>> {
    match there {
        Err(cause) if cause.kind() == io::ErrorKind::NotFound => Ok(None),
        there => there.map(Some),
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
mod tests {
    use super::*;
    use crate::made_up::everything_in;
    use crate::opening::WhoseDoing;
    use std::collections::BTreeMap;
    use std::error::Error;

    fn taken(folder: &Path) -> Result<Folder, OpeningError> {
        Folder::emptied(folder)?.marked()
    }

    /// Whether a folder holds a mark that says this and nothing else, not even an empty folder.
    fn holds_only_a_mark(folder: &Path, that_says: &[u8]) -> io::Result<bool> {
        let mark = BTreeMap::from([(folder.join(MARK), that_says.to_owned())]);
        Ok(everything_in(folder)? == mark && fs::read_dir(folder)?.count() == 1)
    }

    fn is_marked_and_empty(folder: &Path) -> io::Result<bool> {
        holds_only_a_mark(folder, MARK_SAYS.as_bytes())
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
    fn a_folder_with_its_mark_is_emptied_of_all_else_and_the_mark_stays_whatever_it_says() -> Result<(), Box<dyn Error>>
    {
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
            assert!(holds_only_a_mark(&path, mark)?, "{:?}", everything_in(&path)?);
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

    /// It leads to the folder of an index that is open, or to one that is closed or empty, or nowhere.
    #[cfg(unix)]
    #[test]
    fn a_link_in_the_place_of_the_folder_is_refused_and_what_it_leads_to_stays_as_it_is() -> Result<(), Box<dyn Error>>
    {
        let place = tempfile::tempdir()?;
        let [open, closed, empty, nowhere] = ["open", "closed", "empty", "nowhere"].map(|name| place.path().join(name));
        let is_open = taken(&open)?;
        drop(taken(&closed)?);
        fs::create_dir(&empty)?;
        for path in [&open, &closed] {
            fs::create_dir(path.join(STORE))?;
            fs::write(path.join(STORE).join("a file"), "kept")?;
        }
        let hold =
            || [&open, &closed, &empty].into_iter().map(|path| everything_in(path)).collect::<io::Result<Vec<_>>>();
        let before = hold()?;
        for leads_to in [&open, &closed, &empty, &nowhere] {
            let link = place.path().join("link");
            std::os::unix::fs::symlink(leads_to, &link)?;
            // With a slash at its end the system itself would follow it.
            for path in [link.clone(), link.join("")] {
                let refused = Folder::emptied(&path).and_then(Folder::marked);
                assert!(matches!(&refused, Err(OpeningError::NotItsFolder(path)) if *path == link), "{refused:?}");
            }
            assert_eq!(hold()?, before, "{}", leads_to.display());
            fs::remove_file(&link)?;
        }
        assert!(!nowhere.exists());
        drop(is_open);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_has_one_lock_by_whichever_link_above_it_it_is_named() -> Result<(), Box<dyn Error>> {
        let place = tempfile::tempdir()?;
        let (above, link) = (place.path().join("above"), place.path().join("link"));
        fs::create_dir(&above)?;
        std::os::unix::fs::symlink(&above, &link)?;
        let first = taken(&link.join("index"))?;
        for path in [above.join("index"), link.join("index")] {
            let refused = taken(&path);
            assert!(matches!(refused, Err(OpeningError::OpenElsewhere(_))), "{refused:?}");
        }
        drop(first);
        taken(&above.join("index"))?;
        Ok(())
    }

    /// Its other name may be that of a file which somebody keeps.
    #[test]
    fn a_mark_that_stands_is_not_written_over() -> Result<(), Box<dyn Error>> {
        let place = tempfile::tempdir()?;
        let (path, theirs) = (place.path().join("index"), place.path().join("theirs"));
        fs::create_dir(&path)?;
        fs::write(&theirs, "kept")?;
        fs::hard_link(&theirs, path.join(MARK))?;
        taken(&path)?;
        assert_eq!(fs::read_to_string(&theirs)?, "kept");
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
