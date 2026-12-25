//! The store of Ankurah 0.10.2 that a translation is written into. Ankurah's published engine writes all of
//! it: it is given the events, lays out the tables, and works out every record's state anew.

mod import;
mod log;
mod minted;
mod read_back;
pub mod row_order;

use std::error::Error;
use std::path::{Path, PathBuf};

use ankurah::core::error::{MutationError, NodeReadinessError};
use ankurah::core::schema::registration::RegistrationError;
use ankurah::proto::Event;
use ankurah_storage_sqlite::{register_id_bytes, SqliteStorageEngine};
use rusqlite::Connection;

pub use self::minted::MintedComponent;
pub use self::read_back::{Difference, Differences};
use self::row_order::RowOrder;
use super::c8df01cc::shapes::Id32;
use super::c8df01cc::store::sidecar_of;
use super::translation::Translation;

#[derive(Debug, thiserror::Error)]
pub enum NewStoreError {
    #[error("opening the new store: {0}")]
    Open(Box<dyn Error + Send + Sync>),
    #[error("a runtime for Ankurah's node: {0}")]
    Runtime(std::io::Error),
    #[error("Ankurah's node over the new store: {0}")]
    Node(#[from] NodeReadinessError),
    #[error("writing the definitions of {component}: {error}")]
    Definitions { component: &'static str, error: Box<RegistrationError> },
    #[error("importing record {record}: {error}")]
    Import { record: Id32, error: Box<MutationError> },
    #[error("Ankurah warned while it had the new store open:\n  {}", .0.join("\n  "))]
    Warned(Vec<String>),
    #[error("the new store does not hold what was written into it:\n{0}")]
    NotAsWritten(Differences),
    #[error("reading what the engine calls the tables of the new store and their columns: {0}")]
    Names(Box<dyn Error + Send + Sync>),
    #[error("the new store: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("SQLite finds the new store damaged:\n  {}", .0.join("\n  "))]
    Damaged(Vec<String>),
    #[error("{0} is still beside the new store, which should be one file")]
    NotOneFile(PathBuf),
}

/// Writes `translation` into a new store at `path`, where nothing is yet, and reads all of it back. The
/// definitions of `components` are written first, and the rows of every table come to stand in `row_order`.
/// What an error leaves there is no store.
pub fn write(
    path: &Path,
    components: &[MintedComponent],
    translation: &Translation,
    row_order: &RowOrder,
) -> Result<(), NewStoreError> {
    log::without_a_warning(import::import(path, components, translation, row_order))?;
    let definitions: Vec<Event> = components.iter().flat_map(MintedComponent::definitions).collect();
    log::without_a_warning(read_back::read_back(path, &written(&definitions, translation)))?;
    fold(path)
}

/// The events of each record that is written, those of the engine's own writing among them, whose creation
/// event is each `definitions` has.
fn written<'a>(definitions: &'a [Event], translation: &'a Translation) -> Vec<Vec<&'a Event>> {
    let carried = translation.records.iter();
    let carried = carried.map(|record| record.events.iter().map(|event| &event.new).collect());
    definitions.iter().map(|creation| vec![creation]).chain(carried).collect()
}

async fn open(path: &Path) -> Result<SqliteStorageEngine, NewStoreError> {
    SqliteStorageEngine::open(path).await.map_err(|error| NewStoreError::Open(error.into()))
}

/// Takes the write-ahead log into the file, so that the one file is the whole store.
fn fold(path: &Path) -> Result<(), NewStoreError> {
    let store = Connection::open(path)?;
    // An index of the engine's calls it.
    register_id_bytes(&store)?;
    store.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
    let mut check = store.prepare("PRAGMA integrity_check")?;
    let found = check.query_map([], |row| row.get(0))?.collect::<Result<Vec<String>, _>>()?;
    drop(check);
    if found != ["ok"] {
        return Err(NewStoreError::Damaged(found));
    }
    // The last connection to a database takes away what SQLite keeps beside it.
    store.close().map_err(|(_, error)| error)?;
    sidecar_of(path).map_or(Ok(()), |beside| Err(NewStoreError::NotOneFile(beside)))
}

#[cfg(test)]
mod tests;
