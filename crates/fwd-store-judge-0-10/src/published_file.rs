//! Writes a small store of the new format for the tests, encoded with the published types and laid out in
//! the tables as the published engine lays it out. A test makes one row of it wrong with plain SQLite.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use ankurah::property::backend::{PropertyBackend, YrsBackend};
use ankurah::proto::{
    AuthorId, BackendOperation, Clock, Event, EventBody, EventId, Membership, Operation, OperationSet, SystemComponent,
    SystemProperty,
};
use ankurah::{ComponentId, EntityId, PropertyId, Value};
use rusqlite::{params, Connection};
use yrs::{ReadTxn, StateVector, Text, Transact};

use crate::findings::{Check, Findings, Side};
use crate::soundness;
use crate::store::{read, Published, Store, StoreFile};

/// A component `thing` with a property of every kind that fwd's records have, and two things in it: one as
/// it was made, and one with a later event that changes a value, clears another and edits the text.
pub struct Things {
    pub events: Vec<Event>,
    pub component: EntityId,
    pub properties: BTreeMap<&'static str, EntityId>,
    pub first: EntityId,
    pub second: EntityId,
}

type Set = BTreeMap<PropertyId, Option<Value>>;

const PROPERTIES: [(&str, &str, &str); 6] = [
    ("name", "lww", "string"),
    ("count", "lww", "i64"),
    ("done", "lww", "bool"),
    ("maker", "lww", "entityid"),
    ("tags", "lww", "json"),
    ("body", "yrs", "string"),
];

impl Things {
    pub fn new() -> Self {
        let label = |property, text: &str| (PropertyId::System(property), Some(Value::String(text.to_owned())));
        let mut events = vec![creation(
            1,
            vec![
                set([label(SystemProperty::Label, "thing"), label(SystemProperty::Name, "Thing")].into()),
                member(ComponentId::System(SystemComponent::Model)),
            ],
        )];
        let component = events[0].entity_id;
        let mut properties = BTreeMap::new();
        for (at, (name, backend, value_type)) in PROPERTIES.into_iter().enumerate() {
            let entries = [
                label(SystemProperty::Name, name),
                label(SystemProperty::Backend, backend),
                label(SystemProperty::ValueType, value_type),
                (PropertyId::System(SystemProperty::MintedFor), Some(Value::Ref(component))),
            ];
            let operations = vec![set(entries.into()), member(ComponentId::System(SystemComponent::Property))];
            events.push(creation(at as u8 + 2, operations));
            properties.insert(name, events.last().unwrap().entity_id);
        }
        let key = |name| PropertyId::EntityId(properties[name]);
        let mut thing = |nonce: u8, name: &str| {
            let entries = [
                (key("name"), Some(Value::String(name.to_owned()))),
                (key("count"), Some(Value::I64(3))),
                (key("done"), Some(Value::Bool(false))),
                (key("maker"), Some(Value::Ref(component))),
                (key("tags"), Some(Value::Json(serde_json::json!(["a", { "b": 1 }])))),
            ];
            let body = write(&yrs::Doc::with_client_id(u64::from(nonce)), &key("body"), "Some words");
            let operations = vec![set(entries.into()), edit(body), member(ComponentId::EntityId(component))];
            events.push(creation(nonce, operations));
            events.last().unwrap().clone()
        };
        let first = thing(20, "one").entity_id;
        let made = thing(21, "two");
        let body = {
            let document = yrs::Doc::with_client_id(8);
            for operation in made.operations().backend_operations("yrs") {
                let update = <yrs::Update as yrs::updates::decoder::Decode>::decode_v2(&operation.diff).unwrap();
                document.transact_mut().apply_update(update).unwrap();
            }
            write(&document, &key("body"), " and more")
        };
        let entries = [(key("name"), Some(Value::String("the second".to_owned()))), (key("tags"), None)];
        events.push(Event {
            entity_id: made.entity_id,
            parent: Clock::singleton(&made),
            body: EventBody::Update {
                nonce: [22; 32],
                timestamp: 22,
                author: AuthorId::Unknown,
                operations: OperationSet(vec![set(entries.into()), edit(body)]),
            },
        });
        Self { events, component, properties, first, second: made.entity_id }
    }

    /// Writes the store into `folder`.
    pub fn write(&self, folder: &Path) -> PathBuf {
        let path = folder.join("things.sqlite");
        let file = Connection::open(&path).unwrap();
        file.execute_batch(TABLES).unwrap();
        for event in &self.events {
            let parent = serde_json::to_string(&event.parent).unwrap();
            let body = bincode::serialize(&event.body).unwrap();
            let row = params![event.id().to_base64(), event.entity_id.to_base64(), body, parent, nothing_attested()];
            file.execute(r#"INSERT INTO "_ankurah_event" VALUES (?, ?, ?, ?, ?)"#, row).unwrap();
        }
        let tables = [
            (ComponentId::System(SystemComponent::Model), "_ankurah_model"),
            (ComponentId::System(SystemComponent::Property), "_ankurah_property"),
            (ComponentId::EntityId(self.component), "thing"),
        ];
        for (component, table) in tables {
            let key = bincode::serialize(&component).unwrap();
            file.execute(r#"INSERT INTO "_ankurah_sqlite_model_map" VALUES (?, ?)"#, params![key, table]).unwrap();
            file.execute(&format!(r#"CREATE TABLE "{table}" ("id" TEXT PRIMARY KEY)"#), []).unwrap();
            let row = params![key, serde_json::to_string(&PropertyId::Id).unwrap()];
            file.execute(r#"INSERT INTO "_ankurah_sqlite_column_map" VALUES (?, ?, 'id')"#, row).unwrap();
        }
        let mut written = BTreeSet::new();
        for event in &self.events {
            if written.insert(event.entity_id) {
                self.write_record(&file, event.entity_id, &tables);
            }
        }
        path
    }

    fn write_record(&self, file: &Connection, id: EntityId, tables: &[(ComponentId, &str)]) {
        let events: Vec<&Event> = self.events.iter().filter(|event| event.entity_id == id).collect();
        let mut values: BTreeMap<PropertyId, (Option<Value>, (u32, EventId))> = BTreeMap::new();
        let text = yrs::Doc::with_client_id(9);
        for event in &events {
            for change in event.operations().backend_operations("lww") {
                let (_, data): (u8, Vec<u8>) = bincode::deserialize(&change.diff).unwrap();
                for (property, value) in bincode::deserialize::<Set>(&data).unwrap() {
                    values.insert(property, (value, (event.generation(), event.id())));
                }
            }
            for change in event.operations().backend_operations("yrs") {
                let update = <yrs::Update as yrs::updates::decoder::Decode>::decode_v2(&change.diff).unwrap();
                text.transact_mut().apply_update(update).unwrap();
            }
        }
        let mut lww = vec![0xA2];
        lww.extend(bincode::serialize(&values).unwrap());
        let mut buffers = BTreeMap::from([("lww", lww)]);
        let texts = YrsBackend::from_state_buffer(&state_of(&text)).unwrap().property_values();
        if !texts.is_empty() {
            buffers.insert("yrs", state_of(&text));
        }
        let head = serde_json::to_string(&Clock::singleton(events.last().unwrap())).unwrap();
        let row = params![id.to_base64(), bincode::serialize(&buffers).unwrap(), head, nothing_attested()];
        file.execute(r#"INSERT INTO "_ankurah_entity" VALUES (?, ?, ?, ?)"#, row).unwrap();
        let present = values.into_iter().map(|(property, (value, _))| (property, value)).chain(texts);
        let present: Vec<(PropertyId, Value)> = present.filter_map(|(key, value)| Some((key, value?))).collect();
        for Membership::Add(component) in events.iter().flat_map(|event| event.operations().memberships()) {
            let key = bincode::serialize(component).unwrap();
            file.execute(r#"INSERT INTO "_ankurah_entity_model" VALUES (?, ?)"#, params![id.to_base64(), key]).unwrap();
            let table = tables.iter().find(|(of, _)| of == component).unwrap().1;
            file.execute(&format!(r#"INSERT INTO "{table}" ("id") VALUES (?)"#), [id.to_base64()]).unwrap();
            for (property, value) in present.iter() {
                let column = self.name_of(property);
                let row = params![key, serde_json::to_string(property).unwrap(), column];
                if file.execute(r#"INSERT OR IGNORE INTO "_ankurah_sqlite_column_map" VALUES (?, ?, ?)"#, row).unwrap()
                    == 1
                {
                    file.execute(&format!(r#"ALTER TABLE "{table}" ADD COLUMN "{column}""#), []).unwrap();
                }
                let place = if matches!(value, Value::Json(_)) { "jsonb(?)" } else { "?" };
                let update = format!(r#"UPDATE "{table}" SET "{column}" = {place} WHERE "id" = ?"#);
                file.execute(&update, params![in_sql(value), id.to_base64()]).unwrap();
            }
        }
    }

    fn name_of(&self, property: &PropertyId) -> String {
        match property {
            PropertyId::EntityId(id) => self.properties.iter().find(|(_, of)| *of == id).unwrap().0.to_string(),
            _ => property.to_string(),
        }
    }
}

/// The checks of a store by itself that do not hold for the new store in `path`.
pub fn faults(path: &Path) -> BTreeSet<Check> {
    let mut findings = Findings::default();
    let file = StoreFile::open(path).unwrap();
    let store: Store = read::<Published>(&file, Side::New, &mut findings).unwrap();
    soundness::check(&store, Side::New, &mut findings);
    soundness::check_new(&store, &file, &mut findings).unwrap();
    soundness::check_tables(&store, &file, Side::New, &mut findings).unwrap();
    soundness::check_rows(&store, &file, &mut findings).unwrap();
    findings.into_parts().0.into_iter().map(|finding| finding.check).collect()
}

/// The checks that do not hold once `sql` was run on the store of `things`.
pub fn faults_after(things: &Things, sql: &str) -> BTreeSet<Check> {
    let folder = tempfile::tempdir().unwrap();
    let path = things.write(folder.path());
    Connection::open(&path).unwrap().execute_batch(sql).unwrap();
    faults(&path)
}

/// The creation event that `nonce` alone tells from others that do the same.
pub fn creation(nonce: u8, operations: Vec<Operation>) -> Event {
    Event::genesis_from_parts([nonce; 32], u64::from(nonce), AuthorId::Unknown, OperationSet(operations))
}

pub fn set(entries: Set) -> Operation {
    let diff = bincode::serialize(&(2u8, bincode::serialize(&entries).unwrap())).unwrap();
    Operation::Backend { backend: "lww".to_owned(), operations: vec![BackendOperation { diff }] }
}

pub fn member(component: ComponentId) -> Operation {
    Operation::Membership(Membership::Add(component))
}

fn edit(diff: Vec<u8>) -> Operation {
    Operation::Backend { backend: "yrs".to_owned(), operations: vec![BackendOperation { diff }] }
}

/// Adds `more` to the end of a text, and gives the edit.
fn write(document: &yrs::Doc, key: &PropertyId, more: &str) -> Vec<u8> {
    let text = document.get_or_insert_text(key.to_string().as_str());
    let before = document.transact().state_vector();
    text.push(&mut document.transact_mut(), more);
    document.transact().encode_diff_v2(&before)
}

fn state_of(document: &yrs::Doc) -> Vec<u8> {
    document.transact().encode_state_as_update_v2(&StateVector::default())
}

fn nothing_attested() -> Vec<u8> {
    bincode::serialize(&ankurah::proto::AttestationSet::default()).unwrap()
}

fn in_sql(value: &Value) -> rusqlite::types::Value {
    match value {
        Value::String(text) => text.clone().into(),
        Value::I64(number) => (*number).into(),
        Value::Bool(truth) => i64::from(*truth).into(),
        Value::Ref(id) => id.to_base64().into(),
        Value::Json(json) => json.to_string().into(),
        _ => panic!("no thing has a value of this kind"),
    }
}

const TABLES: &str = r#"
CREATE TABLE "_ankurah_meta" ("key" TEXT PRIMARY KEY, "value" TEXT);
INSERT INTO "_ankurah_meta" VALUES ('protocol_version', '1');
CREATE TABLE "_ankurah_entity" ("id" TEXT PRIMARY KEY, "state_buffer" BLOB NOT NULL, "head" TEXT NOT NULL,
    "attestations" BLOB NOT NULL);
CREATE TABLE "_ankurah_event" ("id" TEXT PRIMARY KEY, "entity_id" TEXT NOT NULL, "body" BLOB NOT NULL,
    "parent" TEXT NOT NULL, "attestations" BLOB NOT NULL);
CREATE TABLE "_ankurah_entity_model" ("entity_id" TEXT NOT NULL, "model_key" BLOB NOT NULL,
    PRIMARY KEY ("entity_id", "model_key"));
CREATE TABLE "_ankurah_sqlite_model_map" ("model_key" BLOB PRIMARY KEY,
    "materialization_table_name" TEXT NOT NULL UNIQUE);
CREATE TABLE "_ankurah_sqlite_column_map" ("model_key" BLOB NOT NULL, "property_key" TEXT NOT NULL,
    "column_name" TEXT NOT NULL, PRIMARY KEY ("model_key", "property_key"), UNIQUE ("model_key", "column_name"));
"#;
