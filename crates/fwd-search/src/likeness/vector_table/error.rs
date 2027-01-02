//! Why the table of vectors is closed.

use crate::keeping::derived_file::{says_that_the_file_is_damaged, NotOpened};
use fwd_core::search_contract::modules::embedder::Fingerprint;
use fwd_core::search_contract::modules::vector_index::{NotGiven, VectorIndexError};
use rusqlite::{ffi, ErrorCode};
use std::fmt::Display;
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

    #[error("{}", was_closed(path, source))]
    FailedWhileOpen { path: PathBuf, source: VectorIndexError },

    /// For a handle that is left when the table itself is gone.
    #[error(
        "the table of vectors {} is no longer kept by whoever opened it, so nothing more is read of it by this handle; ask the table that is open now",
        path.display()
    )]
    NoLongerKept { path: PathBuf },
}

fn was_closed(path: &Path, after: &dyn Display) -> String {
    format!("the table of vectors {} was closed after an error: {after}", path.display())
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

    /// What the system did not give, where that is why.
    fn not_given(&self) -> Option<NotGiven> {
        match self {
            VectorTableError::Folder { source, .. } | VectorTableError::Lock { source, .. } => NotGiven::by(source),
            VectorTableError::Open { source, .. } | VectorTableError::Sqlite { source, .. } => {
                not_given_by_sqlites_code(source)
            }
            VectorTableError::FailedWhileOpen { .. }
            | VectorTableError::NotATableOfVectors { .. }
            | VectorTableError::NewerLayout { .. }
            | VectorTableError::BeingFilled { .. }
            | VectorTableError::NotCarriedOver { .. }
            | VectorTableError::Damaged { .. }
            | VectorTableError::AnotherModels { .. }
            | VectorTableError::NoLongerKept { .. } => None,
        }
    }
}

/// What the system did not give, where SQLite gave this error. SQLite passes no number of the system's on, and sorts
/// what the system says into codes of its own.
///
/// It says that the disk is full for one number of the system's alone. So a quota that it finds used up is a failure,
/// though [`NotGiven::Room`] names it.
///
/// It has one code for a file that may not be opened, whatever the system's reason: a folder that stands at the path,
/// or a disk with no room for a new file, comes to that one too.
fn not_given_by_sqlites_code(error: &rusqlite::Error) -> Option<NotGiven> {
    let error = error.sqlite_error()?;
    match (error.code, error.extended_code) {
        // Of the two files beside a database in WAL mode, the one that is shared as memory has a code for itself when
        // it cannot be made longer.
        (ErrorCode::DiskFull, _) | (_, ffi::SQLITE_IOERR_SHMSIZE) => Some(NotGiven::Room),
        // The other codes for a file that can only be read are of one that another process has to bring in order, or
        // that is no longer the one at its path. The first can come of a missing right too: a journal or the shared
        // file has to be brought in order, and this process may only read it. The code does not say which it was.
        (ErrorCode::ReadOnly, ffi::SQLITE_READONLY | ffi::SQLITE_READONLY_DIRECTORY)
        | (ErrorCode::PermissionDenied | ErrorCode::CannotOpen, _) => Some(NotGiven::SomethingElse),
        _ => None,
    }
}

/// The error that the table gives as a vector index does, by the same cases. What is none of the others is a failure
/// with its sentence.
pub(super) fn vector_index_error(why: Arc<VectorTableError>) -> VectorIndexError {
    match &*why {
        VectorTableError::AnotherModels { held, opened_for, .. } => {
            VectorIndexError::AnotherModels { held: held.clone(), asked: opened_for.clone() }
        }
        // A table that was closed stays closed for what closed it, whose case says its reason once.
        VectorTableError::FailedWhileOpen { path, source: VectorIndexError::NoRoom { what, .. } } => {
            VectorIndexError::no_room(was_closed(path, what), why.clone())
        }
        VectorTableError::FailedWhileOpen { path, source: VectorIndexError::RefusedByTheSystem { what, .. } } => {
            VectorIndexError::refused_by_the_system(was_closed(path, what), why.clone())
        }
        _ => VectorIndexError::of(why.not_given(), why.to_string(), why),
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

    /// The word for the case of an error of the contract.
    fn case(error: &VectorIndexError) -> &'static str {
        match error {
            VectorIndexError::NoRoom { .. } => "no room",
            VectorIndexError::RefusedByTheSystem { .. } => "refused",
            VectorIndexError::Failed { .. } => "failed",
            VectorIndexError::AnotherModels { .. } => "another model's",
            VectorIndexError::NotReady(_) => "not ready",
        }
    }

    #[test]
    fn what_the_system_did_not_give_is_told_by_sqlites_code_and_by_the_systems_number() {
        let path = || PathBuf::from("/a/search/vectors.sqlite");
        let of_sqlite = |code| rusqlite::Error::SqliteFailure(ffi::Error::new(code), None);
        for (code, expected) in [
            (ffi::SQLITE_FULL, "no room"),
            (ffi::SQLITE_IOERR_SHMSIZE, "no room"),
            (ffi::SQLITE_READONLY, "refused"),
            (ffi::SQLITE_READONLY_DIRECTORY, "refused"),
            (ffi::SQLITE_PERM, "refused"),
            (ffi::SQLITE_CANTOPEN, "refused"),
            (ffi::SQLITE_READONLY_DBMOVED, "failed"),
            (ffi::SQLITE_BUSY, "failed"),
            (ffi::SQLITE_IOERR, "failed"),
            (ffi::SQLITE_IOERR_WRITE, "failed"),
            (ffi::SQLITE_CORRUPT, "failed"),
            (ffi::SQLITE_NOMEM, "failed"),
        ] {
            let used = VectorTableError::of_sqlite(&path(), of_sqlite(code));
            let opened = VectorTableError::Open { path: path(), source: of_sqlite(code) };
            for why in [used, opened] {
                let error = vector_index_error(Arc::new(why));
                assert_eq!(case(&error), expected, "{code}: {error}");
            }
        }
        // A disk that is full, a right that is not given, and a file that is gone.
        for (number, expected) in [(28, "no room"), (13, "refused"), (2, "failed")] {
            let source = || std::io::Error::from_raw_os_error(number);
            let folder = VectorTableError::Folder { folder: path(), source: source() };
            for why in [folder, VectorTableError::Lock { path: path(), source: source() }] {
                let error = vector_index_error(Arc::new(why));
                assert_eq!(case(&error), expected, "{number}: {error}");
            }
        }
    }

    #[test]
    fn a_table_that_was_closed_gives_the_case_of_what_closed_it_and_its_reason_once() {
        let closed_after = |source| {
            vector_index_error(Arc::new(VectorTableError::FailedWhileOpen { path: PathBuf::from("/a/table"), source }))
        };
        for (source, expected, ends) in [
            (
                VectorIndexError::no_room("it was not written", "full"),
                "no room",
                "since there is no room for it on the disk",
            ),
            (
                VectorIndexError::refused_by_the_system("it was not written", "no right"),
                "refused",
                "since the system refused it",
            ),
            (VectorIndexError::failed("it was not written", "a fault"), "failed", "it was not written"),
        ] {
            let error = closed_after(source);
            assert_eq!(case(&error), expected);
            let sentence = error.to_string();
            let begins = "the table of vectors /a/table was closed after an error: it was not written";
            assert!(sentence.starts_with(begins) && sentence.ends_with(ends), "{sentence}");
            assert_eq!(sentence.matches(ends).count(), 1, "{sentence}");
        }
    }
}
