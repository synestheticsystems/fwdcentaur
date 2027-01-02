//! A file of derived data, as the search index is one and the table of vectors another: how it is opened, what of a
//! file that stands at the path is refused, and when a file is damaged.
//!
//! This is one rule for every kind of such a file. Each kind says for itself what its tables are, how a file of an
//! older layout is brought to this build's, how long it waits at a lock, and by which sentence its reader is told what
//! went wrong.

use crate::keeping::only_filler::{NotTheOnlyFiller, OnlyFiller};
use rusqlite::{Connection, ErrorCode, OpenFlags, Transaction, TransactionBehavior};
use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// By what a file is known for one of its kind, in the two fields of its header that SQLite leaves to an application.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Mark {
    /// Which kind of file it is (`application_id`). Only a new file and one that carries it are written to, so that a
    /// wrong path, the store's own among them, costs no one a file.
    pub(crate) application_id: i32,
    /// Which layout its tables have (`user_version`). The first is 1.
    pub(crate) layout: i32,
}

/// What a file holds when it is opened.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Found {
    /// Nothing: a new file.
    Nothing,
    /// A file of the kind and the layout it is opened as.
    ThisLayout,
    /// One of the kind and of an older layout, by its version.
    OlderLayout(i32),
    /// One of the kind and of a newer layout, by its version.
    NewerLayout(i32),
    /// Something else than a file of the kind.
    AnotherKind,
}

/// Why a file was not opened.
#[derive(Debug)]
pub(crate) enum NotOpened {
    /// The folder it is in could not be made.
    Folder {
        folder: PathBuf,
        source: std::io::Error,
    },
    /// SQLite gave no connection to it.
    Open {
        path: PathBuf,
        source: rusqlite::Error,
    },
    AnotherKind {
        path: PathBuf,
    },
    NewerLayout {
        path: PathBuf,
        found: i32,
        built: i32,
    },
    /// Another process has it open to fill it.
    BeingFilled {
        path: PathBuf,
    },
    /// The lock at `path`, which says who fills it, could not be taken.
    Lock {
        path: PathBuf,
        source: std::io::Error,
    },
    /// SQLite could not read or write it.
    Sqlite {
        path: PathBuf,
        source: rusqlite::Error,
    },
}

impl Mark {
    /// What the file holds. It is read in several steps, so its caller runs it in a transaction: another process may
    /// be laying the file out meanwhile.
    pub(crate) fn found(self, conn: &Connection) -> rusqlite::Result<Found> {
        let application_id: i32 = conn.pragma_query_value(None, "application_id", |row| row.get(0))?;
        if application_id == self.application_id {
            let layout: i32 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
            return Ok(match layout.cmp(&self.layout) {
                Ordering::Less => Found::OlderLayout(layout),
                Ordering::Equal => Found::ThisLayout,
                Ordering::Greater => Found::NewerLayout(layout),
            });
        }
        let holds_something: bool =
            conn.query_row("SELECT EXISTS (SELECT 1 FROM sqlite_schema)", [], |row| row.get(0))?;
        Ok(if application_id == 0 && !holds_something { Found::Nothing } else { Found::AnotherKind })
    }

    /// Marks the file as one of this kind and this layout.
    pub(crate) fn write(self, tx: &Transaction<'_>) -> rusqlite::Result<()> {
        tx.pragma_update(None, "application_id", self.application_id)?;
        tx.pragma_update(None, "user_version", self.layout)
    }
}

/// Opens the file at `path` to fill it, making it and the folder it is in on first use. It is this process's alone to
/// fill for as long as the [`OnlyFiller`] is held.
///
/// `bring_in_order` is given what the file holds, which is nothing, this layout or an older one. What it writes is
/// written in one transaction that has the file to itself, and an error of it leaves the file as it was.
pub(crate) fn open_to_fill<T, E: From<NotOpened>>(
    path: &Path,
    mark: Mark,
    wait_at_a_lock: Duration,
    bring_in_order: impl FnOnce(&Transaction<'_>, Found) -> Result<T, E>,
) -> Result<(Connection, OnlyFiller, T), E> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(|source| NotOpened::Folder { folder: folder.to_path_buf(), source })?;
    }
    let mut conn = connected(path, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE, wait_at_a_lock)?;
    let failed = |source| NotOpened::Sqlite { path: path.to_path_buf(), source };
    // Looked at first, so that nothing is made beside a file that is not to be filled.
    let looking = conn.transaction().map_err(failed)?;
    look_at(&looking, path, mark)?;
    drop(looking);
    let only_filler = only_filler(path)?;
    let brought = brought_in_order(&mut conn, path, mark, bring_in_order)?;
    use_wal_mode(&conn).map_err(failed)?;
    Ok((conn, only_filler, brought))
}

/// A connection to the file at `path` by which it is only read. It makes no file. What the file holds its caller looks
/// at.
pub(crate) fn open_to_read(path: &Path, wait_at_a_lock: Duration) -> Result<Connection, NotOpened> {
    connected(path, OpenFlags::SQLITE_OPEN_READ_ONLY, wait_at_a_lock)
}

/// Whether SQLite met bytes that are no database, and not a lock, a full disk or a statement it does not know.
pub(crate) fn says_that_the_file_is_damaged(error: &rusqlite::Error) -> bool {
    matches!(error.sqlite_error_code(), Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase))
}

fn connected(path: &Path, flags: OpenFlags, wait_at_a_lock: Duration) -> Result<Connection, NotOpened> {
    let conn = Connection::open_with_flags(path, flags | OpenFlags::SQLITE_OPEN_NO_MUTEX)
        .map_err(|source| NotOpened::Open { path: path.to_path_buf(), source })?;
    conn.busy_timeout(wait_at_a_lock).map_err(|source| NotOpened::Sqlite { path: path.to_path_buf(), source })?;
    Ok(conn)
}

/// What the file holds, and an error for one that this build does not fill.
fn look_at(tx: &Transaction<'_>, path: &Path, mark: Mark) -> Result<Found, NotOpened> {
    let found = mark.found(tx).map_err(|source| NotOpened::Sqlite { path: path.to_path_buf(), source })?;
    let path = path.to_path_buf();
    match found {
        Found::Nothing | Found::ThisLayout | Found::OlderLayout(_) => Ok(found),
        Found::NewerLayout(found) => Err(NotOpened::NewerLayout { path, found, built: mark.layout }),
        Found::AnotherKind => Err(NotOpened::AnotherKind { path }),
    }
}

/// The right to fill the file at `path`.
fn only_filler(path: &Path) -> Result<OnlyFiller, NotOpened> {
    OnlyFiller::of(path).map_err(|refused| match refused {
        NotTheOnlyFiller::AnotherFills => NotOpened::BeingFilled { path: path.to_path_buf() },
        NotTheOnlyFiller::Lock { path, source } => NotOpened::Lock { path, source },
    })
}

/// Runs `bring_in_order`. The file is looked at again in the transaction that writes it: another process may have laid
/// it out, and filled it, before this one had the right to fill it.
fn brought_in_order<T, E: From<NotOpened>>(
    conn: &mut Connection,
    path: &Path,
    mark: Mark,
    bring_in_order: impl FnOnce(&Transaction<'_>, Found) -> Result<T, E>,
) -> Result<T, E> {
    let failed = |source| NotOpened::Sqlite { path: path.to_path_buf(), source };
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate).map_err(failed)?;
    let found = look_at(&tx, path, mark)?;
    let brought = bring_in_order(&tx, found)?;
    tx.commit().map_err(failed)?;
    Ok(brought)
}

/// Has the file written in WAL mode, where whoever reads it need not wait for whoever writes it.
fn use_wal_mode(conn: &Connection) -> rusqlite::Result<()> {
    conn.pragma_update(None, "journal_mode", "WAL")?;
    // In WAL mode this syncs at a checkpoint and not at each commit. A power cut can then take the last commits, never
    // the file's soundness, and what it took is made again once the records are next compared with the store.
    conn.pragma_update(None, "synchronous", "NORMAL")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keeping::search_index::made_up::Tested;

    const MARK: Mark = Mark { application_id: 7, layout: 2 };

    /// What a file holds that held nothing when it was looked at, once `meanwhile` was done to it by another process.
    fn found_after(meanwhile: &str) -> Result<Result<Found, NotOpened>, Box<dyn std::error::Error>> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("made-up.sqlite");
        let mut conn = Connection::open(&path)?;
        let looking = conn.transaction()?;
        assert!(matches!(look_at(&looking, &path, MARK), Ok(Found::Nothing)));
        drop(looking);
        Connection::open(&path)?.execute_batch(meanwhile)?;
        Ok(brought_in_order(&mut conn, &path, MARK, |_, found| Ok(found)))
    }

    #[test]
    fn what_another_process_made_of_a_file_since_it_was_looked_at_is_not_written_over() -> Tested {
        let laid_out = found_after("CREATE TABLE made_up (n); PRAGMA application_id = 7; PRAGMA user_version = 2")?;
        assert!(matches!(laid_out, Ok(Found::ThisLayout)), "{laid_out:?}");
        let by_a_newer_build =
            found_after("CREATE TABLE made_up (n); PRAGMA application_id = 7; PRAGMA user_version = 3")?;
        assert!(
            matches!(by_a_newer_build, Err(NotOpened::NewerLayout { found: 3, built: 2, .. })),
            "{by_a_newer_build:?}"
        );
        let for_something_else = found_after("CREATE TABLE made_up (n)")?;
        assert!(matches!(for_something_else, Err(NotOpened::AnotherKind { .. })), "{for_something_else:?}");
        Ok(())
    }
}
