//! The folder that a vector index is kept in: the right to it, whose it is, and what is emptied.
//!
//! In it lie a mark of this module's own, which says what the folder is and whose vectors it holds, and in a folder
//! beneath it the database's store. The lock lies beside the folder and not in it, since the folder is emptied while
//! the lock is held. It is fwd's own and is taken before the database touches anything: the database reads and
//! tidies its files before it takes a lock itself, and two processes would then work on one store.
//!
//! A folder that holds something else, or that a newer build laid out, is refused before anything in it is
//! changed: the caller may have named the wrong place, and two builds used in turn would each empty what the
//! other filled.

use crate::settings::LINKS;
use fwd_core::daemon::try_lock;
use fwd_core::search_contract::modules::embedder::Fingerprint;
use std::error::Error;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// The first line of the mark, by which a folder is this module's.
const WHAT_IT_IS: &str = "a vector index of fwd-search-edge";

/// How this build lays a folder out. Another number means that what stands in it cannot be read as it is.
const LAYOUT: u32 = 1;

const MARK: &str = "mark";

/// The mark while it is written. A folder that holds only this is one whose first opening was cut short.
const MARK_IN_THE_MAKING: &str = "mark.new";

const STORE: &str = "store";

/// Why a vector index did not open, as a sentence a person can act on.
#[derive(Debug, thiserror::Error)]
pub enum OpeningError {
    /// The place may be wrong, so nothing in it was changed.
    #[error("{} holds something else than a vector index of fwd's, and is left as it is", .0.display())]
    NotItsFolder(PathBuf),

    #[error(
        "the vector index in {} was laid out by a newer build of fwd (layout {layout}, where this build \
         knows {}), and is left as it is",
        .folder.display(),
        LAYOUT
    )]
    NewerLayout { folder: PathBuf, layout: u32 },

    /// By this process or by another. One that was dropped counts until its last handle is gone.
    #[error("the vector index in {} is open already", .0.display())]
    OpenElsewhere(PathBuf),

    #[error("{what}")]
    Failed {
        what: String,
        /// The module's own error, whose type its caller need not know.
        #[source]
        cause: Box<dyn Error + Send + Sync>,
    },
}

/// A folder that this process alone may use for as long as this value lives.
#[derive(Debug)]
pub(crate) struct Folder {
    path: PathBuf,
    /// The operating system's lock on a file. It goes with the value, and with the process whatever ends that.
    _lock: File,
}

impl Folder {
    /// Takes the right to `folder`, empties it of whatever this module kept there and marks it as one for the
    /// vectors of `holds`.
    pub fn emptied_for(folder: &Path, holds: &Fingerprint) -> Result<Folder, OpeningError> {
        let lock = locked(folder)?;
        let taken = Folder { path: folder.to_owned(), _lock: lock };
        taken.refuse_what_is_not_its_own()?;
        taken.empty_and_mark(holds).map_err(|cause| failed(folder, "could not be emptied", cause))?;
        Ok(taken)
    }

    /// The folder as its caller named it.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Where the database's store lies.
    pub fn of_the_store(&self) -> PathBuf {
        self.path.join(STORE)
    }

    fn refuse_what_is_not_its_own(&self) -> Result<(), OpeningError> {
        let could_not_be_read = |cause| failed(&self.path, "could not be read", cause);
        let entries = match fs::read_dir(&self.path) {
            Err(cause) if cause.kind() == io::ErrorKind::NotFound => return Ok(()),
            entries => entries.map_err(could_not_be_read)?,
        };
        let names: Vec<_> =
            entries.map(|entry| Ok(entry?.file_name())).collect::<io::Result<_>>().map_err(could_not_be_read)?;
        if names.iter().all(|name| name == MARK_IN_THE_MAKING) {
            return Ok(());
        }
        let not_its_own = || OpeningError::NotItsFolder(self.path.clone());
        if !names.iter().any(|name| name == MARK) {
            return Err(not_its_own());
        }
        // Read as bytes, since a file of another program's by this name need not be text.
        let mark = fs::read(self.path.join(MARK)).map_err(could_not_be_read)?;
        match layout_of(&String::from_utf8_lossy(&mark)).ok_or_else(not_its_own)? {
            layout if layout > LAYOUT => Err(OpeningError::NewerLayout { folder: self.path.clone(), layout }),
            _ => Ok(()),
        }
    }

    fn empty_and_mark(&self, holds: &Fingerprint) -> io::Result<()> {
        match fs::remove_dir_all(self.of_the_store()) {
            Err(cause) if cause.kind() != io::ErrorKind::NotFound => return Err(cause),
            _ => {}
        }
        fs::create_dir_all(&self.path)?;
        // Written beside the mark and then renamed, so that the mark is there whole or not at all: by half of one
        // the next opening would refuse the folder as another's.
        let in_the_making = self.path.join(MARK_IN_THE_MAKING);
        let mut file = File::create(&in_the_making)?;
        file.write_all(mark_for(holds).as_bytes())?;
        file.sync_all()?;
        fs::rename(in_the_making, self.path.join(MARK))
    }
}

/// What a mark says: what the folder is, how it is laid out, how many links its graph has and whose vectors it
/// holds. The first two lines are the same in every layout, so that any build can read them.
fn mark_for(holds: &Fingerprint) -> String {
    let Fingerprint { model, revision, numbers, recipe } = holds;
    format!(
        "{WHAT_IT_IS}\nlayout {LAYOUT}\nlinks {LINKS}\n\
         model {model}\nrevision {revision}\nnumbers {numbers}\nrecipe {recipe}\n"
    )
}

/// The layout that a mark names, and none where it is no mark of this module's.
fn layout_of(mark: &str) -> Option<u32> {
    let mut lines = mark.lines();
    lines.next().filter(|first| *first == WHAT_IT_IS)?;
    lines.next()?.strip_prefix("layout ")?.parse().ok()
}

/// Takes the lock of `folder`, `<folder>.lock` beside it.
fn locked(folder: &Path) -> Result<File, OpeningError> {
    let Some(name) = folder.file_name() else {
        return Err(failed(folder, "could not be locked", "the path does not end in the name of a folder"));
    };
    let mut lock = name.to_owned();
    lock.push(".lock");
    let lock = folder.with_file_name(lock);
    if let Some(parent) = folder.parent() {
        fs::create_dir_all(parent).map_err(|cause| failed(folder, "could not be locked", cause))?;
    }
    let held = try_lock(&lock).map_err(|cause| failed(folder, "could not be locked", cause))?;
    held.ok_or_else(|| OpeningError::OpenElsewhere(folder.to_owned()))
}

/// The error of an opening that did not get far enough to say more than what it could not do.
fn failed(folder: &Path, could_not: &str, cause: impl Into<Box<dyn Error + Send + Sync>>) -> OpeningError {
    OpeningError::Failed { what: format!("the vector index in {} {could_not}", folder.display()), cause: cause.into() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn holds() -> Fingerprint {
        Fingerprint::of_model("made-up", "1", 8)
    }

    /// Every file in `folder`, by its path, with what it holds.
    fn everything_in(folder: &Path) -> io::Result<BTreeMap<PathBuf, Vec<u8>>> {
        let mut files = BTreeMap::new();
        for entry in fs::read_dir(folder)? {
            let path = entry?.path();
            if path.is_dir() {
                files.extend(everything_in(&path)?);
            } else {
                files.insert(path.clone(), fs::read(path)?);
            }
        }
        Ok(files)
    }

    #[test]
    fn a_folder_that_is_not_there_or_is_empty_is_taken_and_marked() -> Result<(), Box<dyn Error>> {
        let place = tempfile::tempdir()?;
        let empty = place.path().join("empty");
        fs::create_dir(&empty)?;
        for path in [empty, place.path().join("not/there/yet")] {
            let folder = Folder::emptied_for(&path, &holds())?;
            assert_eq!(fs::read_to_string(path.join(MARK))?, mark_for(&holds()));
            assert_eq!(folder.path(), path);
            assert!(!folder.of_the_store().exists(), "the database makes its folder itself");
        }
        Ok(())
    }

    #[test]
    fn a_folder_of_its_own_is_emptied_of_its_store_and_marked_anew() -> Result<(), Box<dyn Error>> {
        let place = tempfile::tempdir()?;
        let path = place.path().join("index");
        let folder = Folder::emptied_for(&path, &Fingerprint::of_model("another", "7", 8))?;
        fs::create_dir(folder.of_the_store())?;
        fs::write(folder.of_the_store().join("a file"), "of the database")?;
        drop(folder);
        Folder::emptied_for(&path, &holds())?;
        assert_eq!(everything_in(&path)?, BTreeMap::from([(path.join(MARK), mark_for(&holds()).into_bytes())]));
        Ok(())
    }

    #[test]
    fn a_folder_whose_first_opening_was_cut_short_before_it_was_marked_is_taken() -> Result<(), Box<dyn Error>> {
        let place = tempfile::tempdir()?;
        let path = place.path().join("index");
        fs::create_dir(&path)?;
        fs::write(path.join(MARK_IN_THE_MAKING), "a vector in")?;
        Folder::emptied_for(&path, &holds())?;
        assert_eq!(fs::read_to_string(path.join(MARK))?, mark_for(&holds()));
        Ok(())
    }

    #[test]
    fn a_folder_of_another_program_is_refused_and_no_file_in_it_changes() -> Result<(), Box<dyn Error>> {
        let marks: [Option<&[u8]>; 5] = [
            None,
            Some(b"another program's mark\nlayout 1\n"),
            Some(b"a vector index of fwd-search-edge\n"),
            Some(b"a vector index of fwd-search-edge\nlayout one\n"),
            Some(&[0xff, 0xfe, 0x00]),
        ];
        for mark in marks {
            let place = tempfile::tempdir()?;
            let folder = place.path().join("folder");
            // What an opening that went on would empty.
            fs::create_dir_all(folder.join(STORE))?;
            fs::write(folder.join(STORE).join("theirs"), "kept")?;
            if let Some(mark) = mark {
                fs::write(folder.join(MARK), mark)?;
            }
            let before = everything_in(&folder)?;
            let refused = Folder::emptied_for(&folder, &holds());
            assert!(matches!(&refused, Err(OpeningError::NotItsFolder(path)) if *path == folder), "{refused:?}");
            assert_eq!(everything_in(&folder)?, before);
        }
        Ok(())
    }

    #[test]
    fn a_folder_of_a_newer_layout_is_refused_and_no_file_in_it_changes() -> Result<(), Box<dyn Error>> {
        let place = tempfile::tempdir()?;
        let folder = place.path().join("folder");
        fs::create_dir_all(folder.join(STORE))?;
        fs::write(folder.join(STORE).join("newer"), "kept")?;
        // Of what follows the layout this build knows nothing.
        fs::write(folder.join(MARK), format!("{WHAT_IT_IS}\nlayout {}\nsomething new\n", LAYOUT + 1))?;
        let before = everything_in(&folder)?;
        let refused = Folder::emptied_for(&folder, &holds());
        assert!(
            matches!(refused, Err(OpeningError::NewerLayout { layout, .. }) if layout == LAYOUT + 1),
            "{refused:?}"
        );
        assert_eq!(everything_in(&folder)?, before);
        Ok(())
    }

    #[test]
    fn a_folder_is_taken_once_at_a_time_and_a_refusal_leaves_it_as_it_is() -> Result<(), Box<dyn Error>> {
        let place = tempfile::tempdir()?;
        let path = place.path().join("index");
        let first = Folder::emptied_for(&path, &holds())?;
        fs::create_dir(first.of_the_store())?;
        fs::write(first.of_the_store().join("a file"), "in use")?;
        let before = everything_in(&path)?;
        let refused = Folder::emptied_for(&path, &Fingerprint::of_model("another", "7", 8));
        assert!(matches!(refused, Err(OpeningError::OpenElsewhere(_))), "{refused:?}");
        assert_eq!(everything_in(&path)?, before);
        drop(first);
        Folder::emptied_for(&path, &holds())?;
        Ok(())
    }
}
