//! Why the table of vectors is closed.

use crate::keeping::derived_file::{says_that_the_file_is_damaged, NotOpened};
use fwd_core::search_contract::modules::embedder::Fingerprint;
use fwd_core::search_contract::modules::vector_index::VectorIndexError;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Why the table of vectors at a path is closed, as a sentence its reader can act on. None of these emptied the file
/// or dropped a row of it. Every vector can be made again, but each costs a call to a model, so the crate deletes no
/// file and says which one its reader may.
#[derive(Debug, thiserror::Error)]
pub enum VectorTableError {
    #[error("the folder {} for the table of vectors could not be made: {source}", folder.display())]
    Folder { folder: PathBuf, source: std::io::Error },

    #[error("the table of vectors {} could not be opened: {source}", path.display())]
    Open { path: PathBuf, source: rusqlite::Error },

    #[error(
        "{} is a SQLite file that is no table of vectors of fwd's, so it is left as it is; name the path of the table",
        path.display()
    )]
    NotATableOfVectors { path: PathBuf },

    #[error(
        "the table of vectors {} was laid out by a newer build of fwd (version {found}, where this build reads version {built}), so this build leaves it as it is; use the newer build. {}",
        path.display(),
        to_make_every_vector_again(path)
    )]
    NewerLayout { path: PathBuf, found: i32, built: i32 },

    #[error(
        "the table of vectors {} is being filled by another process, and one fills it at a time: leave it to that one, or end that one first",
        path.display()
    )]
    BeingFilled { path: PathBuf },

    #[error("the lock {}, which says who fills the table of vectors, could not be taken: {source}", path.display())]
    Lock { path: PathBuf, source: std::io::Error },

    #[error(
        "the table of vectors {} was laid out by an older build of fwd (version {found}) and could not be brought to version {built}: {why}. It is left as it was, with every vector it holds. {}",
        path.display(),
        to_make_every_vector_again(path)
    )]
    NotCarriedOver { path: PathBuf, found: i32, built: i32, why: String },

    #[error(
        "the table of vectors {} is damaged, or is no table of vectors: {what}. {}",
        path.display(),
        to_make_every_vector_again(path)
    )]
    Damaged { path: PathBuf, what: String },

    #[error(
        "the table of vectors {} holds the vectors of {held}, and nothing says that {opened_for}, for which this build opens it, is the later model of the two, so they are left as they are; use the build that made them. {}",
        path.display(),
        to_make_every_vector_again(path)
    )]
    AnotherModels { path: PathBuf, held: Box<Fingerprint>, opened_for: Box<Fingerprint> },

    #[error("the table of vectors {} could not be read or written: {source}", path.display())]
    Sqlite { path: PathBuf, source: rusqlite::Error },

    #[error("the table of vectors {} was closed after an error: {source}", path.display())]
    FailedWhileOpen { path: PathBuf, source: VectorIndexError },

    /// For a handle that is left when the table itself is gone.
    #[error(
        "the table of vectors {} is no longer kept by whoever opened it, so nothing more is read of it by this handle; ask the table that is open now",
        path.display()
    )]
    NoLongerKept { path: PathBuf },
}

/// What its reader does who would rather go without what the file at `path` holds.
fn to_make_every_vector_again(path: &Path) -> String {
    format!(
        "To go on without what it holds, first end the process that fills it, which would go on writing into the file that is gone, and then delete {}, and the two files that may stand beside it with -wal and -shm after its name: every vector is then made again",
        path.display()
    )
}

impl From<NotOpened> for VectorTableError {
    fn from(why: NotOpened) -> VectorTableError {
        match why {
            NotOpened::Folder { folder, source } => VectorTableError::Folder { folder, source },
            NotOpened::Open { path, source } => VectorTableError::Open { path, source },
            NotOpened::AnotherKind { path } => VectorTableError::NotATableOfVectors { path },
            NotOpened::NewerLayout { path, found, built } => VectorTableError::NewerLayout { path, found, built },
            NotOpened::BeingFilled { path } => VectorTableError::BeingFilled { path },
            NotOpened::Lock { path, source } => VectorTableError::Lock { path, source },
            NotOpened::Sqlite { path, source } => VectorTableError::of_sqlite(&path, source),
        }
    }
}

impl VectorTableError {
    /// SQLite's error, with the file it was met in.
    pub(super) fn of_sqlite(path: &Path, source: rusqlite::Error) -> VectorTableError {
        let path = path.to_path_buf();
        match says_that_the_file_is_damaged(&source) {
            true => VectorTableError::Damaged { path, what: source.to_string() },
            false => VectorTableError::Sqlite { path, source },
        }
    }
}

/// The error that the table gives as a vector index does. Another model's vectors have a word of their own for a
/// search, so they are told apart, and everything else is a failure with its sentence.
pub(super) fn vector_index_error(why: Arc<VectorTableError>) -> VectorIndexError {
    match &*why {
        VectorTableError::AnotherModels { held, opened_for, .. } => {
            VectorIndexError::AnotherModels { held: held.clone(), asked: opened_for.clone() }
        }
        _ => VectorIndexError::failed(why.to_string(), why),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sentence_that_has_a_file_deleted_names_that_file_alone_and_says_what_it_costs() {
        let path = PathBuf::from("/a/search/vectors.sqlite");
        let model = |model: &str| Box::new(Fingerprint::of_model(model, "1", 8));
        let (held, opened_for) = (model("later"), model("earlier"));
        for error in [
            VectorTableError::NewerLayout { path: path.clone(), found: 2, built: 1 },
            VectorTableError::NotCarriedOver { path: path.clone(), found: 1, built: 2, why: "a row is lost".into() },
            VectorTableError::Damaged { path: path.clone(), what: "a page is unreadable".into() },
            VectorTableError::AnotherModels { path: path.clone(), held, opened_for },
        ] {
            let sentence = error.to_string();
            let (_, what_to_do) = sentence.split_once("first end the process that fills it").expect(&sentence);
            assert!(what_to_do.contains("then delete /a/search/vectors.sqlite, "), "{sentence}");
            assert!(what_to_do.contains("-wal and -shm after its name: every vector is then made again"), "{sentence}");
            assert!(!sentence.contains("folder"), "{sentence}");
        }
    }
}
