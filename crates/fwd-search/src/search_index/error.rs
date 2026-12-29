//! Why the search index could not be opened, read or written.

use super::Keeper;
use std::path::PathBuf;

/// What went wrong with the search index at a path, as a sentence its reader can act on. The file
/// is derived data, so none of these loses anything. The crate itself empties only a file of an older
/// layout: any other that cannot be used is its reader's to delete, since a path may be wrong.
#[derive(Debug, thiserror::Error)]
pub enum SearchIndexError {
    #[error("the folder {} for the search index could not be made: {source}", folder.display())]
    Folder { folder: PathBuf, source: std::io::Error },

    #[error("the search index {} could not be opened: {source}", path.display())]
    Open { path: PathBuf, source: rusqlite::Error },

    #[error("there is no search index at {}: it is made when it is first opened to be filled", path.display())]
    Missing { path: PathBuf },

    #[error(
        "{} is a SQLite file that is no search index of fwd's, so it is left as it is; name the path of the search index",
        path.display()
    )]
    NotASearchIndex { path: PathBuf },

    #[error(
        "the search index {} is being made: search again in a moment. If it stays so, its making was cut off, and it is made when it is next opened to be filled",
        path.display()
    )]
    BeingMade { path: PathBuf },

    #[error(
        "the search index {} is being filled by another process, and one fills it at a time: leave it to that one, or end that one first",
        path.display()
    )]
    BeingFilled { path: PathBuf },

    #[error(
        "the search index {} is kept by the daemon {}, which is another than the one that this search goes by",
        path.display(),
        keeper.instance_id
    )]
    KeptByAnother { path: PathBuf, keeper: Keeper },

    #[error("the lock {}, which says who fills the search index, could not be taken: {source}", path.display())]
    Lock { path: PathBuf, source: std::io::Error },

    #[error(
        "the search index {} was laid out by an older build of fwd (version {found}, where this build reads version {built}); it is emptied and filled again when this build opens it to fill it",
        path.display()
    )]
    OlderLayout { path: PathBuf, found: i32, built: i32 },

    #[error(
        "the search index {} was laid out by a newer build of fwd (version {found}, where this build reads version {built}), so this build leaves it as it is; use the newer build",
        path.display()
    )]
    NewerLayout { path: PathBuf, found: i32, built: i32 },

    #[error(
        "the search index {} is damaged, or is no search index: {source}. If the path is right, first end the process that fills it, which would go on writing into the file that is gone, and then delete the file, and the two that may stand beside it with -wal and -shm after its name: it holds nothing that is not in the store, and it is made again when it is next opened to be filled",
        path.display()
    )]
    Damaged { path: PathBuf, source: rusqlite::Error },

    #[error("the search index {} could not be read or written: {source}", path.display())]
    Sqlite { path: PathBuf, source: rusqlite::Error },
}
