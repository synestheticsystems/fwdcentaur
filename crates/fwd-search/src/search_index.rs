//! The search index: one SQLite file of derived data, at a path its caller gives.
//!
//! Whoever keeps it current opens it to fill it, which makes the file and its tables on first
//! use; a search opens it to read only. One process fills it at a time (`file/only_filler.rs`), and any
//! number search it meanwhile: the file is in WAL mode, where a search reads the last state that was
//! written whole and does not wait for the one being written. At the locks that are left, as when
//! the file is made, each waits its turn. A row of the file names the daemon that keeps it,
//! by which a search sees whose file it has (`keeper.rs`).

mod error;
mod file;
pub mod handed_in;
mod keeper;
#[cfg(test)]
pub(crate) mod made_up;
mod replacements;
pub mod ties;
mod words;

pub use error::SearchIndexError;
use file::OnlyFiller;
pub use keeper::Keeper;
use rusqlite::{Connection, ErrorCode, Transaction, TransactionBehavior};
use std::path::PathBuf;
pub use words::ExcerptError;
pub(crate) use words::Excerpts;

/// The search index, open at a path.
pub struct SearchIndex {
    conn: Connection,
    path: PathBuf,
    /// Held while the search index is open to be filled, and none for one that is only searched.
    _only_filler: Option<OnlyFiller>,
}

impl SearchIndex {
    /// Runs `work`, which only reads, in one transaction, so that all it reads is of one state of
    /// the file whatever another process writes meanwhile.
    pub(crate) fn reading<T>(
        &self,
        work: impl FnOnce(&Connection) -> rusqlite::Result<T>,
    ) -> Result<T, SearchIndexError> {
        self.reading_one_state(|| work(&self.conn).map_err(|source| self.failed(source)))
    }

    /// Runs `work`, whose reads go through [`Self::reading`], so that all of them are of one state of
    /// the file. One within another is of the outer one's state.
    pub(crate) fn reading_one_state<T, E: From<SearchIndexError>>(
        &self,
        work: impl FnOnce() -> Result<T, E>,
    ) -> Result<T, E> {
        if !self.conn.is_autocommit() {
            return work();
        }
        let tx = Transaction::new_unchecked(&self.conn, TransactionBehavior::Deferred);
        let tx = tx.map_err(|source| self.failed(source))?;
        let read = work()?;
        tx.commit().map_err(|source| self.failed(source))?;
        Ok(read)
    }

    /// Runs `work`, which writes, in one transaction that has the file to itself from its beginning:
    /// what `work` reads stands until what it writes of it is written. SQLite waits its turn for
    /// such a transaction, where it refuses at once one that has read and only then writes.
    fn writing<T>(
        &mut self,
        work: impl FnOnce(&Transaction<'_>) -> rusqlite::Result<T>,
    ) -> Result<T, SearchIndexError> {
        let write = |conn: &mut Connection| {
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let written = work(&tx)?;
            tx.commit()?;
            Ok(written)
        };
        write(&mut self.conn).map_err(|source| self.failed(source))
    }

    /// SQLite's error, with the file it met it in.
    fn failed(&self, source: rusqlite::Error) -> SearchIndexError {
        let path = self.path.clone();
        match source.sqlite_error_code() {
            Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase) => SearchIndexError::Damaged { path, source },
            _ => SearchIndexError::Sqlite { path, source },
        }
    }
}
