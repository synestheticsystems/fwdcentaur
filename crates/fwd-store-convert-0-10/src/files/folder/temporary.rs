use std::fs::{self, DirBuilder, Permissions};
use std::io::{self, stderr, Write};
use std::mem;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};

use super::FolderError;
use crate::files::{is_there, FileError};
use crate::stop::Stop;

/// A folder that a run makes for its own work, beside the destination and under a name that no fwd reads. Its
/// owner alone can read it. However the run ends, it is removed with all that is in it, unless it became the
/// destination, or the run is killed. A run that is done with it and goes on [removes](Self::remove) it itself.
#[derive(Debug)]
pub struct TemporaryFolder {
    path: PathBuf,
}

impl TemporaryFolder {
    /// Makes `<destination>.<work>-<the process's id>`, where nothing is at `destination` yet.
    pub fn beside(destination: &Path, work: &str) -> Result<Self, FolderError> {
        if is_there(destination)? {
            return Err(FolderError::Exists(destination.to_owned()));
        }
        let mut path = destination.as_os_str().to_owned();
        path.push(format!(".{work}-{}", std::process::id()));
        let path = PathBuf::from(path);
        DirBuilder::new().mode(0o700).create(&path).map_err(FileError::at(&path))?;
        Ok(Self { path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Gives the folder the name `destination`, where nothing is yet, and the permissions of `like`, unless the run
    /// is asked to end by its last look, right before the rename. What is asked after that look no longer ends it.
    pub fn become_the(self, destination: &Path, like: &Path, stop: Stop) -> Result<(), FolderError> {
        let permissions: Permissions = fs::metadata(like).map_err(FileError::at(like))?.permissions();
        fs::set_permissions(&self.path, permissions).map_err(FileError::at(&self.path))?;
        // A rename would take the place of an empty folder.
        if is_there(destination)? {
            return Err(FolderError::Exists(destination.to_owned()));
        }
        // The last thing before the rename: once the folder has its name, the run has ended well.
        stop.look()?;
        fs::rename(&self.path, destination).map_err(FileError::at(destination))?;
        mem::forget(self);
        Ok(())
    }

    /// Removes the folder with all that is in it. Fails where something of it stays, so that a run does not end
    /// well with a copy of all that a person's store holds beside it.
    pub fn remove(self) -> Result<(), FolderError> {
        let removed = remove(&self.path);
        mem::forget(self);
        removed
    }
}

impl Drop for TemporaryFolder {
    fn drop(&mut self) {
        if let Err(left) = remove(&self.path) {
            // The run has failed already, for a reason of its own. Where nobody hears this any longer there is
            // nobody to tell.
            let _ = writeln!(stderr(), "{left}");
        }
    }
}

fn remove(folder: &Path) -> Result<(), FolderError> {
    // What this does not come to, the removal does not either, and says so.
    let _ = let_the_owner_write(folder);
    fs::remove_dir_all(folder).map_err(|error| FolderError::LeftBehind { path: folder.to_owned(), error })
}

/// Lets the owner write into `folder` and into every folder in it. A copy has the permissions of what it is a copy
/// of, and they can forbid to take a file out of it.
fn let_the_owner_write(folder: &Path) -> io::Result<()> {
    let mode = fs::metadata(folder)?.permissions().mode();
    fs::set_permissions(folder, Permissions::from_mode(mode | 0o700))?;
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            let_the_owner_write(&entry.path())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::panic::catch_unwind;

    use tempfile::TempDir;

    use super::*;

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn it_stands_beside_the_destination_for_its_owner_alone_and_is_gone_after_the_run_even_after_a_panic() {
        let scratch = TempDir::new().unwrap();
        let destination = scratch.path().join("new");
        let folder = TemporaryFolder::beside(&destination, "partial").unwrap();
        let path = folder.path().to_owned();
        assert_eq!(path, scratch.path().join(format!("new.partial-{}", std::process::id())));
        assert_eq!((mode(&path), destination.exists()), (0o700, false));
        fs::write(path.join("half a store"), "").unwrap();
        let run = catch_unwind(move || {
            let _folder = folder;
            panic!("the run fails");
        });
        assert!(run.is_err() && !path.exists());
        assert_eq!(fs::read_dir(scratch.path()).unwrap().count(), 0);
    }

    #[test]
    fn it_is_removed_with_a_folder_in_it_that_nobody_may_write_into_whether_the_run_goes_on_or_ends() {
        let scratch = TempDir::new().unwrap();
        for goes_on in [true, false] {
            let folder = TemporaryFolder::beside(&scratch.path().join("new"), "check").unwrap();
            let kept = folder.path().join("copy/kept");
            fs::create_dir_all(&kept).unwrap();
            fs::write(kept.join("a file"), "").unwrap();
            for folder in [kept.as_path(), kept.parent().unwrap()] {
                fs::set_permissions(folder, Permissions::from_mode(0o555)).unwrap();
            }
            match goes_on {
                true => folder.remove().unwrap(),
                false => drop(folder),
            }
            assert_eq!(fs::read_dir(scratch.path()).unwrap().count(), 0, "goes on: {goes_on}");
        }
    }

    #[test]
    fn it_becomes_the_destination_with_the_permissions_it_is_to_have() {
        let scratch = TempDir::new().unwrap();
        let [destination, like] = ["new", "old"].map(|name| scratch.path().join(name));
        fs::create_dir(&like).unwrap();
        fs::set_permissions(&like, Permissions::from_mode(0o750)).unwrap();
        let folder = TemporaryFolder::beside(&destination, "partial").unwrap();
        fs::write(folder.path().join("a store"), "").unwrap();
        folder.become_the(&destination, &like, Stop::NEVER).unwrap();
        assert!(destination.join("a store").exists());
        assert_eq!(mode(&destination), 0o750);
        assert_eq!(fs::read_dir(scratch.path()).unwrap().count(), 2);
    }

    #[test]
    fn a_destination_that_is_there_is_left_whether_it_was_there_before_or_came_since() {
        let scratch = TempDir::new().unwrap();
        let destination = scratch.path().join("new");
        let folder = TemporaryFolder::beside(&destination, "partial").unwrap();
        fs::create_dir(&destination).unwrap();
        let refused = folder.become_the(&destination, scratch.path(), Stop::NEVER);
        assert!(matches!(refused, Err(FolderError::Exists(there)) if there == destination));
        let refused = TemporaryFolder::beside(&destination, "partial");
        assert!(matches!(refused, Err(FolderError::Exists(there)) if there == destination));
        assert_eq!(fs::read_dir(scratch.path()).unwrap().count(), 1);
    }
}
