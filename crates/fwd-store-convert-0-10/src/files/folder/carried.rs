//! What of a data folder's files is made anew in another: all of them for the old build of fwd, and what a
//! converted folder holds besides its store.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use super::entries::Entries;
use super::{is_of_a_project, DataFolder, FolderError, ANCHORS, DAEMON_SETTINGS, OLD_STORE};
use crate::files::sqlite::database_beside;
use crate::files::FileError;

/// What a converted folder has at `store.sqlite`. Its first line tells a build of fwd that the store is in the
/// file that it names, and is the same in every such folder. What follows is for a person who opens the file.
pub const STORE_SIGNPOST: &str = "\
fwd store: store-0.10.sqlite
This file is no database. The records of this folder are in the file store-0.10.sqlite beside it, in the format
that began with Ankurah 0.10. A build of fwd from before that format cannot read them, and fails when it opens
this file.
";

/// What becomes of a file in another folder.
enum Becomes<'a> {
    Same,
    Text(&'a str),
    Nothing,
}

impl DataFolder {
    /// Copies the folder to `to`, where nothing is yet, for a daemon to serve the copy. The daemon's settings are
    /// left out: by them it would listen on the port of the one that served the folder, and maybe to the
    /// network, and a page or a command that waits for that one would write into the copy.
    pub fn copy_to_be_served(&self, to: &Path) -> Result<(), FolderError> {
        fs::create_dir(to).map_err(FileError::at(to))?;
        self.carry(to, |file| match file == Path::new(DAEMON_SETTINGS) {
            true => Becomes::Nothing,
            false => Becomes::Same,
        })
    }

    /// Writes into the folder `to` what this one becomes besides its store: the signpost in the store's old
    /// place, `checkouts` in the place of the files at those paths, and every other file as it is, but for the
    /// caches of the projects' anchors, which fwd makes again, and what SQLite keeps beside them.
    pub fn carry_beside_the_store(&self, to: &Path, checkouts: &BTreeMap<PathBuf, String>) -> Result<(), FolderError> {
        self.carry(to, |file| {
            if file == Path::new(OLD_STORE) {
                Becomes::Text(STORE_SIGNPOST)
            } else if is_of_a_project(database_beside(file).as_deref().unwrap_or(file), ANCHORS) {
                Becomes::Nothing
            } else {
                checkouts.get(file).map_or(Becomes::Same, |text| Becomes::Text(text))
            }
        })
    }

    /// Writes into `to` what each file `becomes`, every file and folder with the permissions of the one that it
    /// comes of.
    fn carry<'a>(&self, to: &Path, becomes: impl Fn(&Path) -> Becomes<'a>) -> Result<(), FolderError> {
        let Entries { folders, files } = Entries::of(&self.path)?;
        for folder in &folders {
            let to = to.join(folder);
            fs::create_dir(&to).map_err(FileError::at(&to))?;
        }
        for file in &files {
            let (from, to) = (self.path.join(file), to.join(file));
            match becomes(file) {
                Becomes::Same => _ = fs::copy(&from, &to).map_err(FileError::at(&to))?,
                Becomes::Text(text) => {
                    fs::write(&to, text).map_err(FileError::at(&to))?;
                    give_permissions(&from, &to)?;
                }
                Becomes::Nothing => {}
            }
        }
        // Last, and the inner ones first, since these permissions can forbid to write into a folder.
        for folder in folders.iter().rev() {
            give_permissions(&self.path.join(folder), &to.join(folder))?;
        }
        Ok(())
    }

    /// Gives `store` the permissions of this folder's own.
    pub fn give_store_permissions(&self, store: &Path) -> Result<(), FolderError> {
        Ok(give_permissions(&self.store(), store)?)
    }
}

fn give_permissions(from: &Path, to: &Path) -> Result<(), FileError> {
    let permissions = fs::metadata(from).map_err(FileError::at(from))?.permissions();
    fs::set_permissions(to, permissions).map_err(FileError::at(to))
}
