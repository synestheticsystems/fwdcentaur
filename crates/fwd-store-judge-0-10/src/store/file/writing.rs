//! Writes events and records into the file of a store of either format, in the rows an engine would, for the
//! tests that make a store or change one.

use std::collections::BTreeMap;
use std::marker::PhantomData;
use std::path::Path;

use rusqlite::types::Value as Sql;
use rusqlite::{params, Connection, OptionalExtension};

use super::{quoted, register_id_bytes, COMPONENT_TABLES, EVENTS, MEMBERSHIPS, PROPERTY_COLUMNS, RECORDS};
use crate::store::format::{clock_text, column_key, nothing_attested, Writing};
use crate::store::{Catalog, Id, Property, Record, State, Store, Value};

/// Where a record's rows stand in the tables of its components, by the table's name.
pub type RowPlaces = BTreeMap<String, i64>;

pub struct StoreWriter<F> {
    file: Connection,
    format: PhantomData<F>,
}

impl<F: Writing> StoreWriter<F> {
    /// Opens a store whose tables are there.
    pub fn open(path: &Path) -> Self {
        let file = Connection::open(path).unwrap();
        // Nobody else reads the file while it is written, and it is thrown away after the test.
        file.execute_batch("PRAGMA journal_mode = MEMORY; PRAGMA synchronous = OFF").unwrap();
        register_id_bytes(&file).unwrap();
        Self { file, format: PhantomData }
    }

    /// Writes a record of `store` with its events, its state and its row in the table of each of its
    /// components: in its place where `places` gives one, and after the others where it does not.
    pub fn write_record(&self, store: &Store, id: Id, places: &RowPlaces) {
        let record = &store.records[&id];
        for event in store.events_of(record) {
            let row = F::event_row(event);
            let row = params![row.id, row.record, row.body, row.parents, row.attestations];
            let columns = r#""id", "entity_id", "body", "parent", "attestations""#;
            self.run(&format!(r#"INSERT INTO "{EVENTS}" ({columns}) VALUES (?, ?, ?, ?, ?)"#), row);
        }
        if let Some(state) = &record.state {
            self.write_state(id, state);
        }
        for component in &record.components {
            let key = F::component_key(*component);
            let insert = format!(r#"INSERT INTO "{MEMBERSHIPS}" ("entity_id", "model_key") VALUES (?, ?)"#);
            self.run(&insert, params![id.to_string(), key]);
            self.write_row(&store.catalog, id, record, &key, places);
        }
    }

    /// Takes away all that the store has of a record, and says where its rows stood.
    pub fn remove_record(&self, id: Id, record: &Record) -> RowPlaces {
        let mut places = RowPlaces::new();
        for component in &record.components {
            let table = self.table_of(&F::component_key(*component));
            let place = format!(r#"SELECT "rowid" FROM {} WHERE "id" = ?"#, quoted(&table));
            let place = self.file.query_row(&place, [id.to_string()], |row| row.get(0)).unwrap();
            self.run(&format!(r#"DELETE FROM {} WHERE "id" = ?"#, quoted(&table)), [id.to_string()]);
            places.insert(table, place);
        }
        for (table, column) in [(MEMBERSHIPS, "entity_id"), (EVENTS, "entity_id"), (RECORDS, "id")] {
            self.run(&format!(r#"DELETE FROM "{table}" WHERE "{column}" = ?"#), [id.to_string()]);
        }
        places
    }

    fn write_state(&self, id: Id, state: &State) {
        let mut buffers = BTreeMap::from([("lww", F::values_buffer(&state.values))]);
        if !state.text_bytes.is_empty() {
            buffers.insert("yrs", state.text_bytes.clone());
        }
        let buffers = bincode::serialize(&buffers).unwrap();
        let columns = r#""id", "state_buffer", "head", "attestations""#;
        let insert = format!(r#"INSERT INTO "{RECORDS}" ({columns}) VALUES (?, ?, ?, ?)"#);
        self.run(&insert, params![id.to_string(), buffers, clock_text(&state.head), nothing_attested()]);
    }

    /// Writes the record's row in the table of the component with this key: every present value of the record,
    /// also one of another component.
    fn write_row(&self, catalog: &Catalog, id: Id, record: &Record, key: &[u8], places: &RowPlaces) {
        let table = self.table_of(key);
        let insert = format!(r#"INSERT INTO {} ("rowid", "id") VALUES (?, ?)"#, quoted(&table));
        self.run(&insert, params![places.get(&table), id.to_string()]);
        let Some(state) = &record.state else { return };
        let values = state.values.iter().filter_map(|(property, written)| Some((*property, written.value.clone()?)));
        let texts = state.texts.iter().map(|(key, text)| (Property::Defined(*key), Value::Text(text.clone())));
        for (property, value) in values.chain(texts) {
            let column = quoted(&self.column_of(catalog, key, &table, property));
            let place = if matches!(value, Value::Json(_)) { "jsonb(?)" } else { "?" };
            let update = format!(r#"UPDATE {} SET {column} = {place} WHERE "id" = ?"#, quoted(&table));
            self.run(&update, params![in_sql(value), id.to_string()]);
        }
    }

    fn table_of(&self, key: &[u8]) -> String {
        let table = format!(r#"SELECT "materialization_table_name" FROM "{COMPONENT_TABLES}" WHERE "model_key" = ?"#);
        self.file.query_row(&table, [key], |row| row.get(0)).expect("the engine has a table for the component")
    }

    /// The property's column in the component's table, which is added where it is not there: under the
    /// property's name, with a number after it where another property has the name.
    fn column_of(&self, catalog: &Catalog, key: &[u8], table: &str, property: Property) -> String {
        let map = format!(r#""{PROPERTY_COLUMNS}" WHERE "model_key" = ? AND "property_key" = ?"#);
        let row = params![key, column_key(property)];
        let known = self.file.query_row(&format!(r#"SELECT "column_name" FROM {map}"#), row, |row| row.get(0));
        if let Some(column) = known.optional().unwrap() {
            return column;
        }
        let name = catalog.name_of(property);
        let name = name.rsplit('.').next().unwrap();
        let mut names = std::iter::once(name.to_owned()).chain((2..).map(|number| format!("{name}_{number}")));
        let taken = format!(r#"SELECT count(*) FROM "{PROPERTY_COLUMNS}" WHERE "model_key" = ? AND "column_name" = ?"#);
        let is_free = |name: &String| {
            let holders: u64 = self.file.query_row(&taken, params![key, name], |row| row.get(0)).unwrap();
            holders == 0
        };
        let column = names.find(is_free).unwrap();
        let columns = r#""model_key", "property_key", "column_name""#;
        let insert = format!(r#"INSERT INTO "{PROPERTY_COLUMNS}" ({columns}) VALUES (?, ?, ?)"#);
        self.run(&insert, params![key, column_key(property), column]);
        self.run(&format!("ALTER TABLE {} ADD COLUMN {}", quoted(table), quoted(&column)), []);
        column
    }

    fn run(&self, sql: &str, parameters: impl rusqlite::Params) {
        self.file.execute(sql, parameters).unwrap();
    }
}

fn in_sql(value: Value) -> Sql {
    match value {
        Value::I16(number) => i64::from(number).into(),
        Value::I32(number) => i64::from(number).into(),
        Value::I64(number) => number.into(),
        Value::F64(bits) => f64::from_bits(bits).into(),
        Value::Bool(truth) => i64::from(truth).into(),
        Value::Text(text) => text.into(),
        Value::Reference(id) => id.to_string().into(),
        Value::Object(bytes) | Value::Binary(bytes) => bytes.into(),
        Value::Json(json) => json.to_string().into(),
    }
}
