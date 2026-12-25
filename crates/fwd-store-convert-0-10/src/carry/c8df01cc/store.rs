//! Reads the file of a store Ankurah c8df01cc wrote, with plain SQLite, as an unchanging file.
//!
//! No engine of Ankurah opens the file: an engine's open is a read-write open that turns on a
//! write-ahead log and writes beside the file. This open is read-only and `immutable`, so SQLite
//! takes no lock and makes no file.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags, OptionalExtension};

use super::shapes::{decode_exact, AttestationSet, Clock, EventBody, Id32, ModelId, ShapeError, StateBuffers};

/// The tables every SQLite store of that revision has (`storage/sqlite/src/engine.rs:37-43`).
/// Every other table is a component's materialized rows, which the engine registered in its map.
const FIXED_TABLES: [&str; 6] = [
    "_ankurah_meta",
    "_ankurah_entity",
    "_ankurah_event",
    "_ankurah_entity_model",
    "_ankurah_sqlite_model_map",
    "_ankurah_sqlite_column_map",
];

/// The protocol version that revision writes (`proto/src/peering.rs:20`). 0.10.2 writes the same
/// number, so this check cannot tell the two apart: the event shapes do.
const PROTOCOL_VERSION: &str = "1";

/// What the name of a file ends with that SQLite keeps beside a database it has open: its
/// write-ahead log, its shared-memory file, its rollback journal.
pub const SIDECARS: [&str; 3] = ["-wal", "-shm", "-journal"];

/// The first file there is that SQLite keeps beside the database `path` while it is open.
pub fn sidecar_of(path: &Path) -> Option<PathBuf> {
    let beside = |suffix| {
        let mut beside = path.as_os_str().to_owned();
        beside.push(suffix);
        PathBuf::from(beside)
    };
    SIDECARS.into_iter().map(beside).find(|beside| beside.exists())
}

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("reading the store: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("{table} row {rowid}: {error}")]
    Shape { table: String, rowid: i64, error: ShapeError },
    #[error("{0} is beside the store: the store is in use, or was not closed cleanly")]
    NotClosed(PathBuf),
    #[error("the store has no table {0}, which every store of Ankurah's SQLite engine has")]
    NoFixedTable(&'static str),
    #[error("the store records protocol version {found:?}, where {PROTOCOL_VERSION:?} is the one that is read")]
    ProtocolVersion { found: Option<String> },
    #[error("table {0:?} is neither one of Ankurah's own nor one its engine registered for a component")]
    UnknownTable(String),
}

/// One stored event, decoded. `row` is its place in the event table, which is the order the
/// store wrote its events in.
#[derive(Debug, Clone)]
pub struct StoredEvent {
    pub row: i64,
    pub id: Id32,
    pub entity_id: Id32,
    pub parent: Clock,
    pub body: EventBody,
    pub attestations: AttestationSet,
}

/// One stored record state, decoded as far as its buffers by backend name. `row` is its place in
/// the entity table, which is the order the store first wrote its records in.
#[derive(Debug, Clone)]
pub struct StoredState {
    pub row: i64,
    pub id: Id32,
    pub head: Clock,
    pub buffers: StateBuffers,
    pub attestations: AttestationSet,
}

pub struct OldStore {
    conn: Connection,
}

impl OldStore {
    /// Open `path`, and check that it is a SQLite store of that revision's layout with no table
    /// that reading it would pass over.
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        if let Some(beside) = sidecar_of(path) {
            // An immutable open ignores a write-ahead log, so the newest writes would be missed.
            return Err(StoreError::NotClosed(beside));
        }
        let store = Self { conn: open_immutable(path)? };
        // GLOB, since LIKE reads an underscore as any character; SQLite keeps the prefix for its own.
        let mut statement = store.conn.prepare(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT GLOB 'sqlite_*' ORDER BY name",
        )?;
        let tables = statement.query_map([], |row| row.get(0))?.collect::<Result<Vec<String>, _>>()?;
        drop(statement);
        if let Some(missing) = FIXED_TABLES.into_iter().find(|fixed| !tables.iter().any(|table| table == fixed)) {
            return Err(StoreError::NoFixedTable(missing));
        }
        let found: Option<String> = store
            .conn
            .query_row(r#"SELECT "value" FROM "_ankurah_meta" WHERE "key" = 'protocol_version'"#, [], |row| row.get(0))
            .optional()?;
        if found.as_deref() != Some(PROTOCOL_VERSION) {
            return Err(StoreError::ProtocolVersion { found });
        }
        let registered = store.table_names()?;
        let known =
            |table: &String| FIXED_TABLES.contains(&table.as_str()) || registered.iter().any(|(_, name)| name == table);
        if let Some(unknown) = tables.into_iter().find(|table| !known(table)) {
            return Err(StoreError::UnknownTable(unknown));
        }
        Ok(store)
    }

    /// Every event, in the order the store wrote them.
    pub fn events(&self) -> Result<Vec<StoredEvent>, StoreError> {
        const TABLE: &str = "_ankurah_event";
        let mut statement = self.conn.prepare(
            r#"SELECT "rowid", "id", "entity_id", "body", "parent", "attestations" FROM "_ankurah_event" ORDER BY "rowid""#,
        )?;
        let mut rows = statement.query([])?;
        let mut events = Vec::new();
        while let Some(row) = rows.next()? {
            let rowid: i64 = row.get(0)?;
            let shape = in_row(TABLE, rowid);
            let id = Id32::from_base64(&row.get::<_, String>(1)?).map_err(&shape)?;
            let entity_id = Id32::from_base64(&row.get::<_, String>(2)?).map_err(&shape)?;
            let body: EventBody = decode_exact("an event body", &row.get::<_, Vec<u8>>(3)?).map_err(&shape)?;
            let parent = Clock::from_json(&row.get::<_, String>(4)?).map_err(&shape)?;
            let attestations: AttestationSet =
                decode_exact("an event's attestations", &row.get::<_, Vec<u8>>(5)?).map_err(&shape)?;
            events.push(StoredEvent { row: rowid, id, entity_id, parent, body, attestations });
        }
        Ok(events)
    }

    /// Every record's state, in the order the store first wrote them.
    pub fn states(&self) -> Result<Vec<StoredState>, StoreError> {
        const TABLE: &str = "_ankurah_entity";
        let mut statement = self.conn.prepare(
            r#"SELECT "rowid", "id", "state_buffer", "head", "attestations" FROM "_ankurah_entity" ORDER BY "rowid""#,
        )?;
        let mut rows = statement.query([])?;
        let mut states = Vec::new();
        while let Some(row) = rows.next()? {
            let rowid: i64 = row.get(0)?;
            let shape = in_row(TABLE, rowid);
            let id = Id32::from_base64(&row.get::<_, String>(1)?).map_err(&shape)?;
            let buffers: StateBuffers =
                decode_exact("a record's state buffers", &row.get::<_, Vec<u8>>(2)?).map_err(&shape)?;
            let head = Clock::from_json(&row.get::<_, String>(3)?).map_err(&shape)?;
            let attestations: AttestationSet =
                decode_exact("a state's attestations", &row.get::<_, Vec<u8>>(4)?).map_err(&shape)?;
            states.push(StoredState { row: rowid, id, head, buffers, attestations });
        }
        Ok(states)
    }

    /// Every stored membership of a record in a component, in the order the store wrote them.
    pub fn memberships(&self) -> Result<Vec<(Id32, ModelId)>, StoreError> {
        const TABLE: &str = "_ankurah_entity_model";
        let mut statement = self
            .conn
            .prepare(r#"SELECT "rowid", "entity_id", "model_key" FROM "_ankurah_entity_model" ORDER BY "rowid""#)?;
        let mut rows = statement.query([])?;
        let mut memberships = Vec::new();
        while let Some(row) = rows.next()? {
            let shape = in_row(TABLE, row.get(0)?);
            let entity_id = Id32::from_base64(&row.get::<_, String>(1)?).map_err(&shape)?;
            let model: ModelId = decode_exact("a model key", &row.get::<_, Vec<u8>>(2)?).map_err(&shape)?;
            memberships.push((entity_id, model));
        }
        Ok(memberships)
    }

    /// The ids of a component's materialized rows, in the order the table holds them. The engine
    /// writes a record's row anew at every write of its state, so this is the order of last writes.
    pub fn rows_of(&self, table: &str) -> Result<Vec<Id32>, StoreError> {
        let quoted = table.replace('"', "\"\"");
        let mut statement = self.conn.prepare(&format!(r#"SELECT "rowid", "id" FROM "{quoted}" ORDER BY "rowid""#))?;
        let mut rows = statement.query([])?;
        let mut ids = Vec::new();
        while let Some(row) = rows.next()? {
            ids.push(Id32::from_base64(&row.get::<_, String>(1)?).map_err(in_row(table, row.get(0)?))?);
        }
        Ok(ids)
    }

    /// The engine's own map from component to the name of its materialized table.
    pub fn table_names(&self) -> Result<Vec<(ModelId, String)>, StoreError> {
        const TABLE: &str = "_ankurah_sqlite_model_map";
        let mut statement = self.conn.prepare(
            r#"SELECT "rowid", "model_key", "materialization_table_name" FROM "_ankurah_sqlite_model_map" ORDER BY "rowid""#,
        )?;
        let mut rows = statement.query([])?;
        let mut names = Vec::new();
        while let Some(row) = rows.next()? {
            let model: ModelId =
                decode_exact("a model key", &row.get::<_, Vec<u8>>(1)?).map_err(in_row(TABLE, row.get(0)?))?;
            names.push((model, row.get(2)?));
        }
        Ok(names)
    }
}

fn in_row(table: &str, rowid: i64) -> impl Fn(ShapeError) -> StoreError + '_ {
    move |error| StoreError::Shape { table: table.to_owned(), rowid, error }
}

/// Opens a database only to read it, as a file nothing else is writing: SQLite takes no lock and
/// makes no file beside it. It passes over a write-ahead log, so the caller has made sure that none
/// is there.
pub fn open_immutable(path: &Path) -> Result<Connection, rusqlite::Error> {
    // SQLite reads `?` and `#` in such a name as the start of its query or fragment, and `%` as an escape.
    let mut uri = String::from("file:");
    for byte in path.as_os_str().as_encoded_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => uri.push(*byte as char),
            _ => uri.push_str(&format!("%{byte:02X}")),
        }
    }
    uri.push_str("?immutable=1&mode=ro");
    Connection::open_with_flags(uri, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI)
}

#[cfg(test)]
mod tests;
