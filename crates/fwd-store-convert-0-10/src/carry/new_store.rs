//! The store of Ankurah 0.10.2 that a translation is written into, with what is added to it. Ankurah's
//! published engine writes all of it: it is given the events, lays out the tables, and works out every
//! record's state anew.

mod import;
mod log;
mod minted;
mod read_back;
mod replay;
pub mod row_order;

use std::error::Error;
use std::path::{Path, PathBuf};

use ankurah::core::error::{MutationError, NodeReadinessError};
use ankurah::core::schema::registration::RegistrationError;
use ankurah::proto::{Event, Membership};
use ankurah::{ComponentId, EntityId};
use ankurah_storage_sqlite::{register_id_bytes, SqliteStorageEngine};
use rusqlite::Connection;

pub use self::minted::MintedComponent;
pub use self::read_back::{Difference, Differences};
use self::row_order::RowOrder;
use super::added::Added;
use super::c8df01cc::shapes::Id32;
use super::translation::Translation;
use crate::files::sqlite::sidecar_of;
use crate::files::FileError;
use crate::stop::{Stop, Stopped};

#[derive(Debug, thiserror::Error)]
pub enum NewStoreError {
    #[error(transparent)]
    Stopped(#[from] Stopped),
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
    #[error("writing the rows of record {record} anew: {error}")]
    Rows { record: Id32, error: Box<MutationError> },
    #[error("importing {records} added record(s), of which {first} is the first: {error}")]
    ImportAdded { first: EntityId, records: usize, error: Box<MutationError> },
    #[error("a node to replay the new store's events in: {0}")]
    Replay(Box<dyn Error + Send + Sync>),
    #[error("the events of record {record} cannot be replayed: {error}")]
    NotReplayed { record: EntityId, error: Box<MutationError> },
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
    #[error(transparent)]
    File(#[from] FileError),
}

/// All that a new store is to hold.
#[derive(Debug, Clone, Copy)]
pub struct Contents<'a> {
    /// The components whose definitions the engine writes itself, before anything else.
    pub components: &'a [MintedComponent],
    pub translation: &'a Translation,
    pub added: &'a Added,
    /// The order that the rows of every table come to stand in.
    pub row_order: &'a RowOrder,
    /// How many records and how many events there are to be of all of it, by whoever counted them otherwise
    /// than from the events here.
    pub records: usize,
    pub events: usize,
}

impl Contents<'_> {
    /// The events of each record, those of definitions first: Ankurah's engine waits a while for the name of a
    /// table or a column whose definition it was not given yet.
    fn of_each_record<'a>(&'a self, definitions: &'a [Event]) -> Vec<Vec<&'a Event>> {
        let carried = self.translation.records.iter().map(|record| self.added.events_of(record).collect());
        let with_one_event = definitions.iter().chain(self.added.records()).map(|creation| vec![creation]);
        let mut records: Vec<Vec<&Event>> = with_one_event.chain(carried).collect();
        records.sort_by_key(|events| !is_definition(events[0]));
        records
    }
}

/// Whether the record that `creation` makes is one of the catalog's.
fn is_definition(creation: &Event) -> bool {
    let mut components = creation.operations().memberships();
    components.any(|Membership::Add(component)| matches!(component, ComponentId::System(_)))
}

/// Writes `contents` into a new store at `path`, where nothing is yet, and reads all of it back. What an error
/// leaves there is no store.
pub fn write(path: &Path, contents: &Contents, stop: Stop) -> Result<(), NewStoreError> {
    let definitions: Vec<Event> = contents.components.iter().flat_map(MintedComponent::definitions).collect();
    let of_each_record = contents.of_each_record(&definitions);
    log::without_a_warning(import::import(path, contents, &of_each_record, stop))?;
    log::without_a_warning(read_back::read_back(path, contents, &of_each_record, stop))?;
    close(path)
}

async fn open(path: &Path) -> Result<SqliteStorageEngine, NewStoreError> {
    SqliteStorageEngine::open(path).await.map_err(|error| NewStoreError::Open(error.into()))
}

/// Has SQLite check the store, and leaves it as the one file that is all of it.
fn close(path: &Path) -> Result<(), NewStoreError> {
    let store = Connection::open(path)?;
    // An index of the engine's calls it.
    register_id_bytes(&store)?;
    let mut check = store.prepare("PRAGMA integrity_check")?;
    let found = check.query_map([], |row| row.get(0))?.collect::<Result<Vec<String>, _>>()?;
    drop(check);
    if found != ["ok"] {
        return Err(NewStoreError::Damaged(found));
    }
    // The last connection to a database takes its write-ahead log into the file, and the log away.
    store.close().map_err(|(_, error)| error)?;
    sidecar_of(path)?.map_or(Ok(()), |beside| Err(NewStoreError::NotOneFile(beside)))
}

#[cfg(test)]
mod tests;
