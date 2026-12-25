use std::fs::{self, DirBuilder};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

use super::{io, is_there, FolderError};

/// A folder in which a run makes what is to stand at a destination, beside that and under a name that no fwd
/// reads. Its owner alone can read it. However the run ends, it is removed with all that is left in it, unless
/// the run is killed.
#[derive(Debug)]
pub struct Staging {
    path: PathBuf,
}

impl Staging {
    /// Makes the folder for `destination`, where nothing is yet.
    pub fn beside(destination: &Path) -> Result<Self, FolderError> {
        if is_there(destination)? {
            return Err(FolderError::Exists(destination.to_owned()));
        }
        let mut path = destination.as_os_str().to_owned();
        path.push(format!(".partial-{}", std::process::id()));
        let path = PathBuf::from(path);
        DirBuilder::new().mode(0o700).create(&path).map_err(io(&path))?;
        Ok(Self { path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.path) {
            eprintln!("{} is left behind, and can be removed: {error}", self.path.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;
    use std::panic::catch_unwind;

    use tempfile::TempDir;

    use super::*;

    #[test]
    fn it_stands_beside_its_destination_for_its_owner_alone_and_is_gone_after_the_run_even_after_a_panic() {
        let scratch = TempDir::new().unwrap();
        let destination = scratch.path().join("new");
        let staging = Staging::beside(&destination).unwrap();
        let path = staging.path().to_owned();
        assert_eq!((path.parent(), destination.exists()), (Some(scratch.path()), false));
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o700);
        fs::write(path.join("half a store"), "").unwrap();
        let run = catch_unwind(move || {
            let _staging = staging;
            panic!("the run fails");
        });
        assert!(run.is_err() && !path.exists());
        assert_eq!(fs::read_dir(scratch.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_destination_that_is_there_is_refused_and_nothing_is_made() {
        let scratch = TempDir::new().unwrap();
        let destination = scratch.path().join("new");
        fs::write(&destination, "a store").unwrap();
        assert!(matches!(Staging::beside(&destination), Err(FolderError::Exists(there)) if there == destination));
        assert_eq!(fs::read_dir(scratch.path()).unwrap().count(), 1);
    }
}
