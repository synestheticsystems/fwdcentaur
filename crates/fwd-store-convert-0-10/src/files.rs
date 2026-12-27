//! The files that a run is given, and those that it makes.

pub mod folder;
pub mod sqlite;

use std::fs::File;
use std::io;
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

/// In lower-case hex.
pub fn sha256_of(path: &Path) -> Result<String, FileError> {
    let mut sum = Sha256::new();
    let mut file = File::open(path).map_err(FileError::at(path))?;
    io::copy(&mut file, &mut sum).map_err(FileError::at(path))?;
    Ok(format!("{:x}", sum.finalize()))
}
