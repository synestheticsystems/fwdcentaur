//! The files that a run is given, and those that it makes.

pub mod folder;
pub mod sqlite;

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

/// What the system says that stands in the way of a file or a folder.
#[derive(Debug, thiserror::Error)]
#[error("{path}: {error}")]
pub struct FileError {
    pub path: PathBuf,
    pub error: io::Error,
}

impl FileError {
    /// Makes one of the system's error, with the path that was asked for.
    pub fn at(path: &Path) -> impl Fn(io::Error) -> Self + '_ {
        move |error| Self { path: path.to_owned(), error }
    }
}

/// Whether anything has this name, a link that leads nowhere included.
pub fn is_there(path: &Path) -> Result<bool, FileError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(FileError::at(path)(error)),
    }
}

/// Removes a file that a run which fails has made. Where it stays, that is said on the error stream: the run fails for
/// a reason of its own, which this is not to take the place of.
pub fn remove_or_say_so(path: &Path) {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            // Where nobody hears it any longer there is nobody to tell.
            let _ = writeln!(io::stderr(), "{} is left behind, and can be removed: {error}", path.display());
        }
        _ => {}
    }
}

/// In lower-case hex.
pub fn sha256_of(path: &Path) -> Result<String, FileError> {
    let mut sum = Sha256::new();
    let mut file = File::open(path).map_err(FileError::at(path))?;
    io::copy(&mut file, &mut sum).map_err(FileError::at(path))?;
    Ok(format!("{:x}", sum.finalize()))
}
