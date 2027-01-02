//! Why the search index could not be opened, read or written.

use super::Keeper;
use crate::keeping::derived_file::{says_that_the_file_is_damaged, NotOpened};
use rusqlite::{ffi, ErrorCode};
use std::path::{Path, PathBuf};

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

    #[error(
        "the sweep of the search index {} is not ended, since the file could not be used for something that was handed in: begin another",
        path.display()
    )]
    SweepFailed { path: PathBuf },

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

impl From<NotOpened> for SearchIndexError {
    fn from(why: NotOpened) -> SearchIndexError {
        match why {
            NotOpened::Folder { folder, source } => SearchIndexError::Folder { folder, source },
            NotOpened::Open { path, source } => SearchIndexError::Open { path, source },
            NotOpened::AnotherKind { path } => SearchIndexError::NotASearchIndex { path },
            NotOpened::NewerLayout { path, found, built } => SearchIndexError::NewerLayout { path, found, built },
            NotOpened::BeingFilled { path } => SearchIndexError::BeingFilled { path },
            NotOpened::Lock { path, source } => SearchIndexError::Lock { path, source },
            NotOpened::Sqlite { path, source } => SearchIndexError::of_sqlite(&path, source),
        }
    }
}

/// Whose failure an error of the search index is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailedFor {
    /// SQLite refused what was to be written for the one record or relation that was handed in. Any other can be
    /// written all the same, and this one would be refused again as it stands.
    OneRecord,
    /// The file could not be used, so nothing else can be written now either.
    TheFile,
}

impl SearchIndexError {
    /// SQLite's error, with the file at `path`, which it met it in.
    pub(super) fn of_sqlite(path: &Path, source: rusqlite::Error) -> SearchIndexError {
        let path = path.to_path_buf();
        // A filler was killed as it first laid the file out, and left a journal that a connection which only reads
        // cannot roll back. The next that fills the file does. Once the file is in WAL mode there is no such journal.
        if source.sqlite_error().is_some_and(|error| error.extended_code == ffi::SQLITE_READONLY_ROLLBACK) {
            return SearchIndexError::BeingMade { path };
        }
        if says_that_the_file_is_damaged(&source) {
            return SearchIndexError::Damaged { path, source };
        }
        SearchIndexError::Sqlite { path, source }
    }

    /// Whether a search that ended in this may be answered a little later though nobody does anything about it, so
    /// that it is worth looking again: the file is not there or not laid out yet, whoever fills it takes it over, or
    /// another connection holds a lock on it. Of any other the next look gives the same.
    pub fn may_pass(&self) -> bool {
        match self {
            SearchIndexError::Missing { .. }
            | SearchIndexError::BeingMade { .. }
            | SearchIndexError::OlderLayout { .. }
            | SearchIndexError::KeptByAnother { .. } => true,
            SearchIndexError::Open { .. } | SearchIndexError::Sqlite { .. } => self.is_a_lock(),
            SearchIndexError::Folder { .. }
            | SearchIndexError::NotASearchIndex { .. }
            | SearchIndexError::BeingFilled { .. }
            | SearchIndexError::SweepFailed { .. }
            | SearchIndexError::Lock { .. }
            | SearchIndexError::NewerLayout { .. }
            | SearchIndexError::Damaged { .. } => false,
        }
    }

    /// Whether another connection held a lock on the file for longer than this one was to wait at it. The lock that
    /// says who fills the search index is another thing ([`SearchIndexError::BeingFilled`]), and no search meets it.
    pub fn is_a_lock(&self) -> bool {
        match self {
            SearchIndexError::Open { source, .. } | SearchIndexError::Sqlite { source, .. } => {
                matches!(source.sqlite_error_code(), Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked))
            }
            SearchIndexError::Folder { .. }
            | SearchIndexError::Missing { .. }
            | SearchIndexError::NotASearchIndex { .. }
            | SearchIndexError::BeingMade { .. }
            | SearchIndexError::BeingFilled { .. }
            | SearchIndexError::KeptByAnother { .. }
            | SearchIndexError::SweepFailed { .. }
            | SearchIndexError::Lock { .. }
            | SearchIndexError::OlderLayout { .. }
            | SearchIndexError::NewerLayout { .. }
            | SearchIndexError::Damaged { .. } => false,
        }
    }

    /// Whose failure this is, for whoever hands records in one by one: whether to go on with the next. It is asked
    /// of an error that a hand-in gave. One of a call that names no record is the file's whatever this says.
    pub fn failed_for(&self) -> FailedFor {
        match self {
            SearchIndexError::Sqlite { source, .. } => refused_for(source),
            SearchIndexError::Folder { .. }
            | SearchIndexError::Open { .. }
            | SearchIndexError::Missing { .. }
            | SearchIndexError::NotASearchIndex { .. }
            | SearchIndexError::BeingMade { .. }
            | SearchIndexError::BeingFilled { .. }
            | SearchIndexError::KeptByAnother { .. }
            | SearchIndexError::SweepFailed { .. }
            | SearchIndexError::Lock { .. }
            | SearchIndexError::OlderLayout { .. }
            | SearchIndexError::NewerLayout { .. }
            | SearchIndexError::Damaged { .. } => FailedFor::TheFile,
        }
    }
}

/// Whose failure an error of SQLite's is. Each is matched by its name, so that a wrong guess shows here. The binding
/// leaves its list open, and has some errors only with features that fwd does not ask for: what has no name here is
/// the file's, since a sweep that goes on past a failure of the file would wait at it for every record.
fn refused_for(error: &rusqlite::Error) -> FailedFor {
    use rusqlite::Error::*;
    match error {
        SqliteFailure(failure, _) => refused_with(failure.code),
        // A value that SQLite has no form for, met before the statement ran.
        ToSqlConversionFailure(_) => FailedFor::OneRecord,
        SqliteSingleThreadedMode
        | FromSqlConversionFailure(..)
        | IntegralValueOutOfRange(..)
        | Utf8Error(_)
        | NulError(_)
        | InvalidParameterName(_)
        | InvalidPath(_)
        | ExecuteReturnedResults
        | QueryReturnedNoRows
        | InvalidColumnIndex(_)
        | InvalidColumnName(_)
        | InvalidColumnType(..)
        | StatementChangedRows(_)
        | InvalidQuery
        | UnwindingPanic
        | MultipleStatement
        | InvalidParameterCount(..)
        | SqlInputError { .. }
        | InvalidDatabaseIndex(_) => FailedFor::TheFile,
        _ => FailedFor::TheFile,
    }
}

/// Whose failure a statement of the kind `code` is.
fn refused_with(code: ErrorCode) -> FailedFor {
    match code {
        ErrorCode::ConstraintViolation | ErrorCode::TooBig | ErrorCode::TypeMismatch => FailedFor::OneRecord,
        ErrorCode::InternalMalfunction
        | ErrorCode::PermissionDenied
        | ErrorCode::OperationAborted
        | ErrorCode::DatabaseBusy
        | ErrorCode::DatabaseLocked
        | ErrorCode::OutOfMemory
        | ErrorCode::ReadOnly
        | ErrorCode::OperationInterrupted
        | ErrorCode::SystemIoFailure
        | ErrorCode::DatabaseCorrupt
        | ErrorCode::NotFound
        | ErrorCode::DiskFull
        | ErrorCode::CannotOpen
        | ErrorCode::FileLockingProtocolFailed
        | ErrorCode::SchemaChanged
        | ErrorCode::ApiMisuse
        | ErrorCode::NoLargeFileSupport
        | ErrorCode::AuthorizationForStatementDenied
        | ErrorCode::ParameterOutOfRange
        | ErrorCode::NotADatabase
        | ErrorCode::Unknown => FailedFor::TheFile,
        _ => FailedFor::TheFile,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keeping::search_index::made_up::{self, Tested};
    use crate::search::SearchError;
    use std::time::Duration;

    /// Each result code of SQLite's that is an error, by its number, beside the codes for whom it failed.
    #[test]
    fn what_sqlite_refuses_for_the_values_it_was_given_is_the_records_and_every_other_code_the_files() {
        let of_the_record = [ffi::SQLITE_CONSTRAINT, ffi::SQLITE_TOOBIG, ffi::SQLITE_MISMATCH];
        let of_the_file = [
            ffi::SQLITE_ERROR,
            ffi::SQLITE_INTERNAL,
            ffi::SQLITE_PERM,
            ffi::SQLITE_ABORT,
            ffi::SQLITE_BUSY,
            ffi::SQLITE_LOCKED,
            ffi::SQLITE_NOMEM,
            ffi::SQLITE_READONLY,
            ffi::SQLITE_INTERRUPT,
            ffi::SQLITE_IOERR,
            ffi::SQLITE_CORRUPT,
            ffi::SQLITE_NOTFOUND,
            ffi::SQLITE_FULL,
            ffi::SQLITE_CANTOPEN,
            ffi::SQLITE_PROTOCOL,
            ffi::SQLITE_SCHEMA,
            ffi::SQLITE_MISUSE,
            ffi::SQLITE_NOLFS,
            ffi::SQLITE_AUTH,
            ffi::SQLITE_RANGE,
            ffi::SQLITE_NOTADB,
        ];
        let with = |code| rusqlite::Error::SqliteFailure(ffi::Error::new(code), None);
        for code in of_the_record {
            assert_eq!(refused_for(&with(code)), FailedFor::OneRecord, "{}", with(code));
        }
        for code in of_the_file {
            assert_eq!(refused_for(&with(code)), FailedFor::TheFile, "{}", with(code));
        }
        let number_too_large = rusqlite::Error::ToSqlConversionFailure("it does not fit".into());
        assert_eq!(refused_for(&number_too_large), FailedFor::OneRecord);
        assert_eq!(refused_for(&rusqlite::Error::QueryReturnedNoRows), FailedFor::TheFile);
    }

    /// Every error a search index can give, one of each variant, beside whether it may pass and whether it is a lock.
    #[test]
    fn what_may_pass_is_what_another_is_about_to_mend_and_a_lock_is_told_apart_from_it() {
        let path = || std::path::PathBuf::from("search.sqlite");
        let io = || std::io::Error::other("no such device");
        let sqlite = |code| rusqlite::Error::SqliteFailure(ffi::Error::new(code), None);
        let open = |code| SearchIndexError::Open { path: path(), source: sqlite(code) };
        let used = |code| SearchIndexError::Sqlite { path: path(), source: sqlite(code) };
        let keeper = Keeper { instance_id: "daemon-b".into() };
        for (error, may_pass, is_a_lock) in [
            (SearchIndexError::Missing { path: path() }, true, false),
            (SearchIndexError::BeingMade { path: path() }, true, false),
            (SearchIndexError::OlderLayout { path: path(), found: 1, built: 2 }, true, false),
            (SearchIndexError::KeptByAnother { path: path(), keeper }, true, false),
            (open(ffi::SQLITE_BUSY), true, true),
            (open(ffi::SQLITE_CANTOPEN), false, false),
            (used(ffi::SQLITE_BUSY), true, true),
            (used(ffi::SQLITE_BUSY_RECOVERY), true, true),
            (used(ffi::SQLITE_LOCKED), true, true),
            (used(ffi::SQLITE_IOERR), false, false),
            (used(ffi::SQLITE_FULL), false, false),
            (SearchIndexError::Folder { folder: path(), source: io() }, false, false),
            (SearchIndexError::NotASearchIndex { path: path() }, false, false),
            (SearchIndexError::BeingFilled { path: path() }, false, false),
            (SearchIndexError::SweepFailed { path: path() }, false, false),
            (SearchIndexError::Lock { path: path(), source: io() }, false, false),
            (SearchIndexError::NewerLayout { path: path(), found: 2, built: 1 }, false, false),
            (SearchIndexError::Damaged { path: path(), source: sqlite(ffi::SQLITE_CORRUPT) }, false, false),
        ] {
            assert_eq!((error.may_pass(), error.is_a_lock()), (may_pass, is_a_lock), "{error}");
            let of_a_search = SearchError::SearchIndex(error);
            assert_eq!((of_a_search.may_pass(), of_a_search.is_a_lock()), (may_pass, is_a_lock), "{of_a_search}");
        }
        let of_the_query = SearchError::NoWord;
        assert!(!of_the_query.may_pass() && !of_the_query.is_a_lock());
    }

    /// As SQLite itself gives them, through a hand-in: a constraint, a file that another writes, and one that may
    /// not be written.
    #[test]
    fn a_hand_in_that_is_refused_for_its_record_is_told_from_one_that_the_file_failed() -> Tested {
        let mut scratch = made_up::search_index()?;
        let task = made_up::task("task-a", "Count the lanterns");
        let whose = |handed: Result<_, SearchIndexError>| handed.map_err(|failed| failed.failed_for());

        let another = made_up::another_connection(&scratch)?;
        another.execute_batch(
            "CREATE TRIGGER refused BEFORE INSERT ON record WHEN NEW.id = 'task-a'
             BEGIN SELECT RAISE(ABORT, 'refused by a test'); END",
        )?;
        assert_eq!(whose(scratch.hand_in(&task)), Err(FailedFor::OneRecord));
        another.execute_batch("DROP TRIGGER refused")?;

        scratch.conn.busy_timeout(Duration::ZERO)?;
        another.execute_batch("BEGIN IMMEDIATE")?;
        assert_eq!(whose(scratch.hand_in(&task)), Err(FailedFor::TheFile));
        another.execute_batch("ROLLBACK")?;
        scratch.conn.pragma_update(None, "query_only", true)?;
        assert_eq!(whose(scratch.hand_in(&task)), Err(FailedFor::TheFile));
        scratch.conn.pragma_update(None, "query_only", false)?;
        assert!(scratch.hand_in(&task).is_ok());
        Ok(())
    }
}
