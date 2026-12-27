//! A new store read back through Ankurah's engine and held to what was written into it.

mod replay;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::mem::discriminant;
use std::path::Path;

use ankurah::core::error::{MutationError, RetrievalError};
use ankurah::core::property::backend::{backend_from_string, LWWBackend, PropertyBackend};
use ankurah::core::storage::StorageEngine;
use ankurah::proto::{Event, EventId, Membership, State};
use ankurah::{ComponentId, EntityId, PropertyId};
use ankurah_storage_common::naming;
use rusqlite::Connection;

use self::replay::Replay;
use super::{open, Contents, NewStoreError};
use crate::carry::added::head;
use crate::carry::by_sort::write_by_sort;
use crate::stop::Stop;

/// One thing in a new store that is not what was written.
#[derive(Debug, thiserror::Error)]
pub enum Difference {
    #[error("record {record} cannot be read: {error}")]
    NotRead { record: EntityId, error: RetrievalError },
    #[error("the events of record {record} are not the ones that were written")]
    Events { record: EntityId },
    #[error("the head of record {record} is not its last events")]
    Head { record: EntityId },
    #[error("record {record} is not in the components that its events add it to")]
    Components { record: EntityId },
    #[error("what record {record} holds in the backend {backend:?} does not decode: {error}")]
    State { record: EntityId, backend: String, error: RetrievalError },
    #[error("the events of record {record} cannot be replayed: {error}")]
    NotReplayed { record: EntityId, error: Box<MutationError> },
    #[error("what record {record} holds in the backend {backend:?} is not, byte for byte, what a replay of its events gives")]
    NotAsReplayed { record: EntityId, backend: String },
    #[error("the value of record {record} under {property} names no event of the record as the one that wrote it")]
    Writer { record: EntityId, property: PropertyId },
    #[error("the store holds {stored} {what}, where {expected} were expected")]
    Count { what: &'static str, stored: usize, expected: usize },
    #[error("the table {0:?} is named after the id of its component")]
    TableNamedByAnId(String),
    #[error("the column {column:?} of the table {table:?} is named after the id of its property")]
    ColumnNamedByAnId { table: String, column: String },
}

#[derive(Debug)]
pub struct Differences(pub Vec<Difference>);

impl fmt::Display for Differences {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_by_sort(f, &self.0, |a, b| discriminant(a) == discriminant(b))
    }
}

/// Holds the store at `path` to `written`, the events of each record of `contents` with those of definitions
/// first, and to the counts that `contents` gives. All of it is read before it is refused.
pub(super) async fn read_back(
    path: &Path,
    contents: &Contents<'_>,
    written: &[Vec<&Event>],
    stop: Stop<'_>,
) -> Result<(), NewStoreError> {
    let engine = open(path).await?;
    let replay = Replay::new().await?;
    let mut differences = Vec::new();
    for events in written {
        stop.look()?;
        let record = events[0].entity_id;
        let read = async {
            let state = engine.get_state(record).await?;
            Ok((state.payload.state, engine.dump_entity_events(record).await?))
        };
        match read.await {
            Ok((state, stored)) => {
                let stored = stored.into_iter().map(|event| (event.payload.id(), event.payload)).collect();
                let found = differences.len();
                of_a_record(record, &state, &stored, events, &mut differences);
                // Where something is wrong already, the replay would only tell it once more.
                if differences.len() == found {
                    match replay.state_after(record, &stored).await {
                        Ok(replayed) => differences.extend(not_as_replayed(record, &state, &replayed)),
                        Err(error) => differences.push(Difference::NotReplayed { record, error }),
                    }
                }
            }
            Err(error) => differences.push(Difference::NotRead { record, error }),
        }
    }
    drop(engine);
    of_the_whole(&Connection::open(path)?, contents, &mut differences)?;
    match differences.is_empty() {
        true => Ok(()),
        false => Err(NewStoreError::NotAsWritten(Differences(differences))),
    }
}

fn of_a_record(
    record: EntityId,
    state: &State,
    stored: &BTreeMap<EventId, Event>,
    written: &[&Event],
    differences: &mut Vec<Difference>,
) {
    let written: BTreeMap<EventId, &Event> = written.iter().map(|event| (event.id(), *event)).collect();
    if !stored.iter().eq(written.iter().map(|(id, event)| (id, *event))) {
        differences.push(Difference::Events { record });
    }
    if state.head != head(written.values().copied()) {
        differences.push(Difference::Head { record });
    }
    let added = written.values().flat_map(|event| event.operations().memberships());
    if state.memberships != added.map(|Membership::Add(component)| *component).collect() {
        differences.push(Difference::Components { record });
    }
    for (backend, buffer) in state.state_buffers.iter() {
        let refused = |error| Difference::State { record, backend: backend.clone(), error };
        if backend != LWWBackend::property_backend_name() {
            differences.extend(backend_from_string(backend, Some(buffer)).err().map(refused));
            continue;
        }
        match LWWBackend::from_state_buffer(buffer) {
            Ok(values) => {
                let is_known = |writer: EventId| written.contains_key(&writer);
                let properties = values.properties().into_iter();
                let without = properties.filter(|property| !values.get_event_id(property).is_some_and(is_known));
                differences.extend(without.map(|property| Difference::Writer { record, property }));
            }
            Err(error) => differences.push(refused(error)),
        }
    }
}

/// What `record` holds in other bytes than its events give when they are `replayed`. Ankurah's own tool refuses a
/// store for one such state, also where the two say the same. The head and the components have been held to the
/// events themselves.
fn not_as_replayed(record: EntityId, state: &State, replayed: &State) -> Vec<Difference> {
    let (stored, replayed) = (&state.state_buffers, &replayed.state_buffers);
    let backends: BTreeSet<&String> = stored.keys().chain(replayed.keys()).collect();
    let differing = backends.into_iter().filter(|backend| stored.get(*backend) != replayed.get(*backend));
    differing.map(|backend| Difference::NotAsReplayed { record, backend: backend.clone() }).collect()
}

/// What no one record shows: that there is nothing in the store beside them, and what the engine called its
/// tables and their columns, which it does once and for good.
fn of_the_whole(
    store: &Connection,
    contents: &Contents,
    differences: &mut Vec<Difference>,
) -> Result<(), NewStoreError> {
    for (what, table, expected) in
        [("records", "_ankurah_entity", contents.records), ("events", "_ankurah_event", contents.events)]
    {
        let stored = store.query_row(&format!(r#"SELECT count(*) FROM "{table}""#), [], |row| row.get(0))?;
        if stored != expected {
            differences.push(Difference::Count { what, stored, expected });
        }
    }
    let mut tables = store.prepare(
        r#"SELECT "materialization_table_name", "model_key" FROM "_ankurah_sqlite_model_map" ORDER BY "rowid""#,
    )?;
    let tables = tables.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
    let tables: Vec<(String, Vec<u8>)> = tables.collect::<Result<_, _>>()?;
    let mut columns = store.prepare(
        r#"SELECT "column_name", "property_key" FROM "_ankurah_sqlite_column_map" WHERE "model_key" = ? ORDER BY "rowid""#,
    )?;
    for (table, key) in tables {
        for column in columns.query_map([&key], |row| Ok((row.get(0)?, row.get(1)?)))? {
            let (column, key): (String, String) = column?;
            let property = serde_json::from_str(&key).map_err(|error| NewStoreError::Names(error.into()))?;
            if matches!(property, PropertyId::EntityId(id) if is_named_by(&column, "p", &id)) {
                differences.push(Difference::ColumnNamedByAnId { table: table.clone(), column });
            }
        }
        let component = bincode::deserialize(&key).map_err(|error| NewStoreError::Names(error))?;
        if matches!(component, ComponentId::EntityId(id) if is_named_by(&table, "m", &id)) {
            differences.push(Difference::TableNamedByAnId(table));
        }
    }
    Ok(())
}

/// Whether the engine made `name` of `id`, for want of a definition that gives a name.
fn is_named_by(name: &str, prefix: &str, id: &EntityId) -> bool {
    naming::fallback(prefix, id, |_| false).is_ok_and(|shortest| name.starts_with(&shortest))
}
