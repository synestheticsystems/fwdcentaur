use std::error::Error;
use std::io;
use std::path::PathBuf;

/// Why the model was not loaded. Whichever it is, nothing of it is left in memory.
#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    /// The model's files were not put in place, or not all of them.
    #[error("the embedding model's folder {} lacks {}", folder.display(), files.join(", "))]
    Missing { folder: PathBuf, files: Vec<&'static str> },

    /// A file is there and is not the one of the pinned revision.
    #[error("{} is not the embedding model's file: its SHA-256 is {found}, where {expected} was expected", file.display())]
    Altered { file: PathBuf, found: String, expected: &'static str },

    /// A file is there and could not be opened or read, or there was no memory to read it into, which the
    /// source tells apart.
    #[error("{} could not be read into memory", file.display())]
    Unreadable { file: PathBuf, source: io::Error },

    /// The files are the right ones, and the model could not be made from them on this machine, which may
    /// have no graphics processor for it.
    #[error("the embedding model could not be started on this machine's graphics processor")]
    NotStarted(#[source] Box<dyn Error + Send + Sync>),
}
