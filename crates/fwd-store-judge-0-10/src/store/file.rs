//! The SQLite file of a store, read as one that does not change, and its rows as they stand. Both
//! formats keep the same tables; what the blobs in them say is each format's own.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};

use rusqlite::functions::FunctionFlags;
use rusqlite::types::Value as Sql;
use rusqlite::{Connection, OpenFlags, Row};

use super::id::Id;
use crate::findings::Side;

const META: &str = "_ankurah_meta";
pub const COMPONENT_TABLES: &str = "_ankurah_sqlite_model_map";
pub const PROPERTY_COLUMNS: &str = "_ankurah_sqlite_column_map";
pub const RECORDS: &str = "_ankurah_entity";
pub const EVENTS: &str = "_ankurah_event";
pub const MEMBERSHIPS: &str = "_ankurah_entity_model";
/// The ordered maps, which the new engine alone has and nothing of fwd's asks for.
const MAPS: &str = "_ankurah_map";

/// The tables that either engine keeps beside the ones it makes for components.
const FIXED_TABLES: [&str; 6] = [META, COMPONENT_TABLES, PROPERTY_COLUMNS, RECORDS, EVENTS, MEMBERSHIPS];

/// What both Ankurahs write into a store they make, and refuse a store without.
const PROTOCOL_VERSION: &str = "1";

/// What the names of the files end in that SQLite keeps beside a database which is not closed.
pub const SIDECARS: [&str; 3] = ["-wal", "-shm", "-journal"];

#[derive(Debug, thiserror::Error)]
pub enum FileError {
    #[error("{0} is not there")]
    Absent(PathBuf),
    #[error(
        "{0} has the name of what SQLite keeps beside a database that was not closed: what that holds would be missed"
    )]
    NotClosed(PathBuf),
    #[error("{path}: {source}")]
    Unread { path: PathBuf, source: io::Error },
    #[error("{path}: {source}")]
    Sqlite { path: PathBuf, source: rusqlite::Error },
    #[error("{path}: a store of the protocol version {found:?}, not \"1\"")]
    Version { path: PathBuf, found: Option<String> },
}

pub struct StoreFile {
    path: PathBuf,
    connection: Connection,
}

pub struct EventRow {
    pub id: String,
    pub record: String,
    pub body: Vec<u8>,
    pub parents: String,
    pub attestations: Vec<u8>,
}

pub struct StateRow {
    pub id: String,
    pub buffers: Vec<u8>,
    pub head: String,
    pub attestations: Vec<u8>,
}

/// A property's column in the table of one component.
pub struct ColumnRow {
    pub component: Vec<u8>,
    pub property: String,
    pub column: String,
}

impl StoreFile {
    pub fn open(path: &Path) -> Result<Self, FileError> {
        if !path.is_file() {
            return Err(FileError::Absent(path.to_owned()));
        }
        for ending in SIDECARS {
            let mut beside = path.as_os_str().to_owned();
            beside.push(ending);
            let beside = PathBuf::from(beside);
            match beside.symlink_metadata() {
                Ok(_) => return Err(FileError::NotClosed(beside)),
                Err(source) if source.kind() == io::ErrorKind::NotFound => {}
                Err(source) => return Err(FileError::Unread { path: beside, source }),
            }
        }
        let sqlite = |source| FileError::Sqlite { path: path.to_owned(), source };
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI;
        let connection = Connection::open_with_flags(unchanging(path), flags).map_err(sqlite)?;
        register_id_bytes(&connection).map_err(sqlite)?;
        let file = Self { path: path.to_owned(), connection };
        let versions = file
            .rows(&format!(r#"SELECT "value" FROM "{META}" WHERE "key" = 'protocol_version'"#), |row| {
                row.get::<_, Option<String>>(0)
            })?;
        match versions.into_iter().next().flatten() {
            Some(version) if version == PROTOCOL_VERSION => Ok(file),
            found => Err(FileError::Version { path: file.path, found }),
        }
    }

    /// Every event, in the order they were stored.
    pub fn events(&self) -> Result<Vec<EventRow>, FileError> {
        let columns = r#""id", "entity_id", "body", "parent", "attestations""#;
        self.rows(&format!(r#"SELECT {columns} FROM "{EVENTS}" ORDER BY "rowid""#), |row| {
            Ok(EventRow {
                id: row.get(0)?,
                record: row.get(1)?,
                body: row.get(2)?,
                parents: row.get(3)?,
                attestations: row.get(4)?,
            })
        })
    }

    pub fn states(&self) -> Result<Vec<StateRow>, FileError> {
        let columns = r#""id", "state_buffer", "head", "attestations""#;
        self.rows(&format!(r#"SELECT {columns} FROM "{RECORDS}" ORDER BY "rowid""#), |row| {
            Ok(StateRow { id: row.get(0)?, buffers: row.get(1)?, head: row.get(2)?, attestations: row.get(3)? })
        })
    }

    /// Each record with the key of each component it is in.
    pub fn memberships(&self) -> Result<Vec<(String, Vec<u8>)>, FileError> {
        let query = format!(r#"SELECT "entity_id", "model_key" FROM "{MEMBERSHIPS}" ORDER BY "rowid""#);
        self.rows(&query, |row| Ok((row.get(0)?, row.get(1)?)))
    }

    /// The key of each component the engine keeps a table for, with the table's name.
    pub fn component_tables(&self) -> Result<Vec<(Vec<u8>, String)>, FileError> {
        let query =
            format!(r#"SELECT "model_key", "materialization_table_name" FROM "{COMPONENT_TABLES}" ORDER BY "rowid""#);
        self.rows(&query, |row| Ok((row.get(0)?, row.get(1)?)))
    }

    pub fn property_columns(&self) -> Result<Vec<ColumnRow>, FileError> {
        let query =
            format!(r#"SELECT "model_key", "property_key", "column_name" FROM "{PROPERTY_COLUMNS}" ORDER BY "rowid""#);
        self.rows(&query, |row| Ok(ColumnRow { component: row.get(0)?, property: row.get(1)?, column: row.get(2)? }))
    }

    /// The tables that are none of the fixed ones of the engine that a store of this side is kept by.
    pub fn other_tables(&self, side: Side) -> Result<BTreeSet<String>, FileError> {
        let query =
            r#"SELECT "name" FROM "sqlite_master" WHERE "type" = 'table' AND "name" NOT LIKE 'sqlite\_%' ESCAPE '\'"#;
        let mut tables: BTreeSet<String> = self.rows(query, |row| row.get(0))?.into_iter().collect();
        tables.retain(|name| !FIXED_TABLES.contains(&name.as_str()) && (side == Side::Old || name != MAPS));
        Ok(tables)
    }

    /// The key of each of the engine's settings but for the version, which every store has that could be opened.
    /// A second version is among them.
    pub fn settings_beside_the_version(&self) -> Result<Vec<String>, FileError> {
        let query = format!(r#"SELECT "key" FROM "{META}" ORDER BY "key" IS NOT 'protocol_version'"#);
        Ok(self.rows(&query, |row| row.get(0))?.into_iter().skip(1).collect())
    }

    /// The triggers and the views of the store, by name.
    pub fn triggers_and_views(&self) -> Result<Vec<String>, FileError> {
        self.rows(r#"SELECT "name" FROM "sqlite_master" WHERE "type" IN ('trigger', 'view')"#, |row| row.get(0))
    }

    /// How many entries the new engine's ordered maps hold; none where the table is not there.
    pub fn map_entries(&self) -> Result<u64, FileError> {
        let query = format!(r#"SELECT count(*) FROM "sqlite_master" WHERE "type" = 'table' AND "name" = '{MAPS}'"#);
        if self.rows(&query, |row| row.get::<_, u64>(0))? == [0] {
            return Ok(0);
        }
        Ok(self.rows(&format!(r#"SELECT count(*) FROM "{MAPS}""#), |row| row.get::<_, u64>(0))?.into_iter().sum())
    }

    /// The columns of a table by name.
    pub fn columns_of(&self, table: &str) -> Result<BTreeMap<String, ColumnKind>, FileError> {
        let query = format!("PRAGMA table_xinfo({})", quoted(table));
        let columns = self.rows(&query, |row| {
            let kind = if row.get::<_, i64>("hidden")? == 0 { ColumnKind::Written } else { ColumnKind::Generated };
            Ok((row.get("name")?, kind))
        })?;
        Ok(columns.into_iter().collect())
    }

    /// The ids in a component's table, in the order of its rows.
    pub fn ids_in(&self, table: &str) -> Result<Vec<String>, FileError> {
        self.rows(&format!(r#"SELECT "id" FROM {} ORDER BY "rowid""#, quoted(table)), |row| row.get(0))
    }

    /// The rows of a component's table: each id, with the columns asked for. A column of JSON stands
    /// there in SQLite's binary form and is given as its text; what is there in another form is given as
    /// no bytes at all, which no JSON value is.
    pub fn rows_of(&self, table: &str, columns: &[Column<'_>]) -> Result<Vec<(String, Vec<Sql>)>, FileError> {
        let mut selected = vec![r#""id""#.to_owned()];
        selected.extend(columns.iter().map(|column| match column.holds_json {
            true => {
                let name = quoted(column.name);
                format!("CASE WHEN {name} IS NULL THEN NULL WHEN json_valid({name}, 8) THEN json({name}) ELSE x'' END")
            }
            false => quoted(column.name),
        }));
        self.rows(&format!("SELECT {} FROM {}", selected.join(", "), quoted(table)), |row| {
            let values = (1..=columns.len()).map(|at| row.get(at)).collect::<Result<_, _>>()?;
            Ok((row.get(0)?, values))
        })
    }

    /// What SQLite says of the file's own order: `ok`, or its complaints.
    pub fn integrity(&self) -> Result<Vec<String>, FileError> {
        self.rows("PRAGMA integrity_check", |row| row.get(0))
    }

    fn rows<T>(&self, query: &str, read: impl FnMut(&Row<'_>) -> rusqlite::Result<T>) -> Result<Vec<T>, FileError> {
        let read_all =
            || -> rusqlite::Result<Vec<T>> { self.connection.prepare(query)?.query_map([], read)?.collect() };
        read_all().map_err(|source| FileError::Sqlite { path: self.path.clone(), source })
    }
}

/// A row that cannot be read, as a finding names it: by its table and its place there, since nothing in the row itself
/// need tell it from another. The place is counted from 1 in the order of `rowid`, in which a [`StoreFile`] lists the
/// rows of each table for this. It is not the `rowid`, which leaves numbers out where a row was deleted or replaced.
pub fn name_of_row(table: &str, place: usize) -> String {
    format!("row {place} of the table {table}")
}

/// Where what stands in a column comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColumnKind {
    /// From whoever writes the row.
    Written,
    /// From SQLite, which works it out from other columns and lets nobody write it.
    Generated,
}

/// A column to read, and whether JSON stands in it.
pub struct Column<'a> {
    pub name: &'a str,
    pub holds_json: bool,
}

/// Gives SQLite the function of the engines' own by which they index records by an id's bytes. SQLite needs it
/// before it checks that index.
fn register_id_bytes(connection: &Connection) -> rusqlite::Result<()> {
    let deterministic = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC;
    connection.create_scalar_function("ankurah_id_bytes", 1, deterministic, |call| {
        Ok(Id::from_text(&call.get::<String>(0)?).map(|id| id.0.to_vec()))
    })
}

fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// The address by which SQLite takes `path` for a file that nobody writes, and writes nothing beside it.
fn unchanging(path: &Path) -> String {
    let mut address = String::from("file:");
    for byte in path.as_os_str().as_encoded_bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' => address.push(char::from(*byte)),
            _ => address.push_str(&format!("%{byte:02X}")),
        }
    }
    address + "?immutable=1&mode=ro"
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod writing;
#[cfg(test)]
pub use writing::{RowPlaces, StoreWriter};
