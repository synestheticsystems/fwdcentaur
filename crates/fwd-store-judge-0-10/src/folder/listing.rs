//! What stands in a folder and in those below it, by the paths from there, with the permissions of each.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use super::FolderError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    File,
    Folder,
    /// A link, a socket, or whatever else is neither.
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub kind: Kind,
    /// The permission bits, with the three that stand above those of the user, the group and the others.
    pub mode: u32,
}

/// Does not have the folder itself, whose own permissions are no part of what stands in it.
#[derive(Default)]
pub struct Listing(BTreeMap<PathBuf, Entry>);

impl Listing {
    pub fn of(folder: &Path) -> Result<Self, FolderError> {
        let mut listing = Self::default();
        listing.add(folder, Path::new(""))?;
        Ok(listing)
    }

    fn add(&mut self, folder: &Path, below: &Path) -> Result<(), FolderError> {
        let path = folder.join(below);
        let unread = |source| FolderError::Unread { path: path.clone(), source };
        for entry in fs::read_dir(&path).map_err(unread)? {
            let entry = entry.map_err(unread)?;
            let name = below.join(entry.file_name());
            // Of a link this is what the link itself is, and not what it leads to.
            let metadata = entry.metadata().map_err(unread)?;
            let kind = match metadata.file_type() {
                kind if kind.is_dir() => Kind::Folder,
                kind if kind.is_file() => Kind::File,
                _ => Kind::Other,
            };
            if kind == Kind::Folder {
                self.add(folder, &name)?;
            }
            self.0.insert(name, Entry { kind, mode: metadata.permissions().mode() & 0o7777 });
        }
        Ok(())
    }

    pub fn get(&self, path: &Path) -> Option<Entry> {
        self.0.get(path).copied()
    }

    pub fn has(&self, kind: Kind, path: &Path) -> bool {
        self.get(path).is_some_and(|entry| entry.kind == kind)
    }

    /// The paths of everything of this kind.
    pub fn all(&self, kind: Kind) -> impl Iterator<Item = &Path> {
        self.entries().filter(move |(_, entry)| entry.kind == kind).map(|(path, _)| path)
    }

    pub fn entries(&self) -> impl Iterator<Item = (&Path, Entry)> {
        self.0.iter().map(|(path, entry)| (path.as_path(), *entry))
    }

    /// The first path at which the two do not have the same thing with the same permissions.
    pub fn first_that_differs<'a>(&'a self, other: &'a Self) -> Option<&'a Path> {
        let differs = |path: &&Path| self.get(path) != other.get(path);
        self.0.keys().chain(other.0.keys()).map(PathBuf::as_path).find(differs)
    }
}
