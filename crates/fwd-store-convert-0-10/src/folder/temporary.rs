use std::fs::{self, DirBuilder, Permissions};
use std::io::{stderr, Write};
use std::mem;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

use super::{io, is_there, FolderError};

/// A folder that a run makes for its own work, beside the destination and under a name that no fwd reads. Its
/// owner alone can read it. However the run ends, it is removed with all that is in it, unless it became the
/// destination, or the run is killed.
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
        DirBuilder::new().mode(0o700).create(&path).map_err(io(&path))?;
        Ok(Self { path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Gives the folder the name `destination`, where nothing is yet, and the permissions of `like`.
    pub fn become_the(self, destination: &Path, like: &Path) -> Result<(), FolderError> {
        let permissions: Permissions = fs::metadata(like).map_err(io(like))?.permissions();
        fs::set_permissions(&self.path, permissions).map_err(io(&self.path))?;
        // A rename would take the place of an empty folder.
        if is_there(destination)? {
            return Err(FolderError::Exists(destination.to_owned()));
        }
        fs::rename(&self.path, destination).map_err(io(destination))?;
        mem::forget(self);
        Ok(())
    }
}

impl Drop for TemporaryFolder {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.path) {
            // Where nobody hears it any longer there is nobody to tell.
            let _ = writeln!(stderr(), "{} is left behind, and can be removed: {error}", self.path.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;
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
    fn it_becomes_the_destination_with_the_permissions_it_is_to_have() {
        let scratch = TempDir::new().unwrap();
        let [destination, like] = ["new", "old"].map(|name| scratch.path().join(name));
        fs::create_dir(&like).unwrap();
        fs::set_permissions(&like, Permissions::from_mode(0o750)).unwrap();
        let folder = TemporaryFolder::beside(&destination, "partial").unwrap();
        fs::write(folder.path().join("a store"), "").unwrap();
        folder.become_the(&destination, &like).unwrap();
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
        let refused = folder.become_the(&destination, scratch.path());
        assert!(matches!(refused, Err(FolderError::Exists(there)) if there == destination));
        let refused = TemporaryFolder::beside(&destination, "partial");
        assert!(matches!(refused, Err(FolderError::Exists(there)) if there == destination));
        assert_eq!(fs::read_dir(scratch.path()).unwrap().count(), 1);
    }
}
