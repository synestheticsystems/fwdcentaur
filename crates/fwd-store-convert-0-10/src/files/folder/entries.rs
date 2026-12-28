use std::fs;
use std::path::{Path, PathBuf};

use super::FolderError;
use crate::files::FileError;

/// What is in a folder at any depth, by the paths from it, each folder before what is in it.
#[derive(Debug, Default)]
pub(super) struct Entries {
    pub folders: Vec<PathBuf>,
    pub files: Vec<PathBuf>,
}

impl Entries {
    /// Refuses a folder that holds anything else than files and folders, a link among them.
    pub fn of(folder: &Path) -> Result<Self, FolderError> {
        let mut entries = Self::default();
        entries.add(folder, Path::new(""))?;
        Ok(entries)
    }

    fn add(&mut self, folder: &Path, inside: &Path) -> Result<(), FolderError> {
        let path = folder.join(inside);
        let found = fs::read_dir(&path).and_then(|found| found.collect::<Result<Vec<_>, _>>());
        let mut found = found.map_err(FileError::at(&path))?;
        found.sort_by_key(|entry| entry.file_name());
        for entry in found {
            let kind = entry.file_type().map_err(FileError::at(&entry.path()))?;
            let inside = inside.join(entry.file_name());
            if kind.is_dir() {
                self.folders.push(inside.clone());
                self.add(folder, &inside)?;
            } else if kind.is_file() {
                self.files.push(inside);
            } else {
                return Err(FolderError::Special(entry.path()));
            }
        }
        Ok(())
    }
}
