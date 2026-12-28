//! Writes a small store of the new format for the tests, encoded with the published types and laid out in
//! the tables as the published engine lays it out. A test makes one row of it wrong with plain SQLite.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use ankurah::proto::{
    AttestationSet, AuthorId, BackendOperation, Clock, Event, EventBody, Membership, Operation, OperationSet,
    SystemComponent, SystemProperty,
};
use ankurah::{ComponentId, EntityId, PropertyId, Value};
use rusqlite::{params, Connection};
use yrs::{ReadTxn, Text, Transact};

use crate::findings::{Check, Finding, Findings, Side};
use crate::soundness;
use crate::store::{read, EventRow, Format, NewFormat, RowPlaces, Store, StoreFile, StoreWriter};
use crate::test_stores::carried::Events;

/// A component with a property of every kind that fwd's records have, and two things in it: one as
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
    /// With the component labelled `thing`.
    pub fn new() -> Self {
        Self::of_a_component_labelled("thing")
    }

    pub fn of_a_component_labelled(component_label: &str) -> Self {
        let label = |property, text: &str| (PropertyId::System(property), Some(Value::String(text.to_owned())));
        let mut events = vec![creation(
            1,
            vec![
                set([label(SystemProperty::Label, component_label), label(SystemProperty::Name, "Thing")].into()),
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
        events.push(update(22, &made, vec![set(entries.into()), edit(body)]));
        Self { events, component, properties, first, second: made.entity_id }
    }

    /// Gives a property another name by a later event. It stays under the old one in `properties`.
    pub fn rename_property(&mut self, property: &str, name: &str) {
        let id = self.properties[property];
        let made = self.events.iter().find(|event| event.entity_id == id).unwrap();
        let entry = (PropertyId::System(SystemProperty::Name), Some(Value::String(name.to_owned())));
        self.events.push(update(23, made, vec![set([entry].into())]));
    }

    /// Writes the store into `folder`.
    pub fn write(&self, folder: &Path) -> PathBuf {
        let path = folder.join("things.sqlite");
        let file = Connection::open(&path).unwrap();
        file.execute_batch(TABLES).unwrap();
        for (component, table) in [
            (ComponentId::System(SystemComponent::Model), "_ankurah_model"),
            (ComponentId::System(SystemComponent::Property), "_ankurah_property"),
            (ComponentId::EntityId(self.component), "thing"),
        ] {
            let key = bincode::serialize(&component).unwrap();
            file.execute(r#"INSERT INTO "_ankurah_sqlite_model_map" VALUES (?, ?)"#, params![key, table]).unwrap();
            file.execute(&format!(r#"CREATE TABLE "{table}" ("id" TEXT PRIMARY KEY)"#), []).unwrap();
            let row = params![key, serde_json::to_string(&PropertyId::Id).unwrap()];
            file.execute(r#"INSERT INTO "_ankurah_sqlite_column_map" VALUES (?, ?, 'id')"#, row).unwrap();
        }
        drop(file);
        let store = store_of(&self.events);
        let writer = StoreWriter::<NewFormat>::open(&path);
        let mut written = BTreeSet::new();
        for event in &store.events {
            if written.insert(event.record) {
                writer.write_record(&store, event.record, &RowPlaces::new());
            }
        }
        path
    }
}

/// The store that these events give.
pub fn store_of(events: &[Event]) -> Store {
    let rows = events.iter().map(|event| EventRow {
        id: event.id().to_base64(),
        record: event.entity_id.to_base64(),
        body: bincode::serialize(&event.body).unwrap(),
        parents: serde_json::to_string(&event.parent).unwrap(),
        attestations: bincode::serialize(&AttestationSet::default()).unwrap(),
    });
    let events = rows.map(|row| NewFormat::event(&row).unwrap()).collect();
    Events { events, order: BTreeMap::new() }.store()
}

/// Each place where a check of a store by itself does not hold for the new store in `path`.
fn findings(path: &Path) -> Vec<Finding> {
    let mut findings = Findings::default();
    let file = StoreFile::open(path).unwrap();
    let store: Store = read::<NewFormat>(&file, Side::New, &mut findings).unwrap();
    soundness::check(&store, Side::New, &mut findings);
    soundness::check_new(&store, &file, &mut findings).unwrap();
    soundness::check_tables(&store, &file, Side::New, &mut findings).unwrap();
    soundness::check_rows(&store, &file, &mut findings).unwrap();
    findings.into_parts().0
}

/// The checks of a store by itself that do not hold for the new store in `path`.
pub fn faults(path: &Path) -> BTreeSet<Check> {
    findings(path).into_iter().map(|finding| finding.check).collect()
}

/// The checks that do not hold once `sql` was run on the store of `things`.
pub fn faults_after(things: &Things, sql: &str) -> BTreeSet<Check> {
    findings_after(things, sql).into_iter().map(|finding| finding.check).collect()
}

/// Each place where a check does not hold once `sql` was run on the store of `things`.
pub fn findings_after(things: &Things, sql: &str) -> Vec<Finding> {
    let folder = tempfile::tempdir().unwrap();
    let path = things.write(folder.path());
    Connection::open(&path).unwrap().execute_batch(sql).unwrap();
    findings(&path)
}

/// The SQL that makes a table anew without the key that keeps a row from standing in it twice.
pub fn without_its_key(table: &str) -> String {
    format!(
        r#"ALTER TABLE "{table}" RENAME TO "keyed"; CREATE TABLE "{table}" AS SELECT * FROM "keyed"; DROP TABLE "keyed";"#
    )
}

/// The creation event that `nonce` alone tells from others that do the same.
pub fn creation(nonce: u8, operations: Vec<Operation>) -> Event {
    Event::genesis_from_parts([nonce; 32], u64::from(nonce), AuthorId::Unknown, OperationSet(operations))
}

/// The event that follows `parent` alone.
fn update(nonce: u8, parent: &Event, operations: Vec<Operation>) -> Event {
    Event {
        entity_id: parent.entity_id,
        parent: Clock::singleton(parent),
        body: EventBody::Update {
            nonce: [nonce; 32],
            timestamp: u64::from(nonce),
            author: AuthorId::Unknown,
            operations: OperationSet(operations),
        },
    }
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
