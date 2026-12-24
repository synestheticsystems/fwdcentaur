//! Stores written row by row through the shapes, for tests of what no build of fwd writes.

use std::collections::BTreeMap;

use rusqlite::{params, Connection};
use serde::Serialize;
use tempfile::TempDir;

use super::shapes::*;
use super::store::OldStore;
use super::survey::{Survey, SurveyError};

pub type Values<'a> = &'a [(PropertyId, Option<Value>)];

/// The events of a store, from which its other rows are worked out as Ankurah works them out.
pub struct Made {
    root: Id32,
    /// Each with the record it is of, in the order they are written.
    events: Vec<(Id32, Id32, Clock, EventBody)>,
}

impl Made {
    /// A store that holds a system root and nothing else.
    pub fn with_a_root() -> Self {
        let mut made = Self { root: Id32([0; 32]), events: Vec::new() };
        let item = (PropertyId::System(SystemProperty::Item), Some(Value::String("root".into())));
        made.root = made.create(None, &[ModelId::System(SystemModel::System)], &[item]);
        made
    }

    /// A record as a node makes one.
    pub fn record(&mut self, components: &[ModelId], values: Values) -> Id32 {
        self.create(Some(self.root), components, values)
    }

    fn create(&mut self, system: Option<Id32>, components: &[ModelId], values: Values) -> Id32 {
        let (nonce, timestamp) = self.next();
        let operations = operations(components, values);
        let body = EventBody::Genesis { system, nonce, timestamp, author: AuthorId::Unknown, operations };
        let parent = Clock::default();
        let id = event_id(&Id32([0; 32]), &parent, &body);
        self.events.push((id, id, parent, body));
        id
    }

    /// One event more on `record`, after all that it has.
    pub fn update(&mut self, record: Id32, components: &[ModelId], values: Values) -> Id32 {
        self.update_after(self.head(&record), record, components, values)
    }

    /// One event more on `record`, whose maker knew of the events of `parent` and of no later one.
    pub fn update_after(&mut self, parent: Clock, record: Id32, components: &[ModelId], values: Values) -> Id32 {
        let (nonce, timestamp) = self.next();
        let operations = operations(components, values);
        let body = EventBody::Update { nonce, timestamp, author: AuthorId::Unknown, operations };
        let id = event_id(&record, &parent, &body);
        self.events.push((id, record, parent, body));
        id
    }

    /// Writes `event` into the store a second time.
    pub fn write_again(&mut self, event: Id32) {
        let written = self.events.iter().find(|(id, ..)| *id == event).expect("an event of this store").clone();
        self.events.push(written);
    }

    /// The definition of a component, as a node registers one, with its one property.
    pub fn component(&mut self, label: &str, property: &str) -> (ModelId, PropertyId) {
        let text = |key, text: &str| (PropertyId::System(key), Some(Value::String(text.into())));
        let reference = |key, id| (PropertyId::System(key), Some(Value::EntityId(id)));
        use SystemProperty::*;
        let component = self.record(&[ModelId::System(SystemModel::Model)], &[text(Label, label), text(Name, label)]);
        let defined =
            [text(Name, property), reference(MintedFor, component), text(Backend, "lww"), text(ValueType, "string")];
        let property = self.record(&[ModelId::System(SystemModel::Property)], &defined);
        let optional = (PropertyId::System(Optional), Some(Value::Bool(false)));
        let declared = [reference(Model, component), reference(Property, property), optional];
        self.record(&[ModelId::System(SystemModel::ModelProperty)], &declared);
        (ModelId::EntityId(component), PropertyId::EntityId(property))
    }

    /// A nonce and a time that no event before had.
    fn next(&self) -> ([u8; 32], u64) {
        let nth = self.events.len() as u64 + 1;
        let mut nonce = [0; 32];
        nonce[..8].copy_from_slice(&nth.to_le_bytes());
        (nonce, nth)
    }

    fn head(&self, record: &Id32) -> Clock {
        let of_record = || self.events.iter().filter(|(_, of, ..)| of == record);
        let followed = |id: &Id32| of_record().any(|(_, _, parent, _)| parent.0.iter().any(|(_, named)| named == id));
        let mut tips: Vec<(u32, Id32)> = of_record()
            .filter(|(id, ..)| !followed(id))
            .map(|(id, _, parent, _)| (parent.child_generation(), *id))
            .collect();
        tips.sort_by_key(|(_, id)| *id);
        tips.dedup();
        Clock(tips)
    }

    pub fn survey(&self) -> Result<Survey, SurveyError> {
        let scratch = TempDir::new().unwrap();
        let path = scratch.path().join("store.sqlite");
        self.write(&Connection::open(&path).unwrap());
        Survey::read(&OldStore::open(&path)?)
    }

    /// The tables have no keys, so that a row can be there twice.
    fn write(&self, db: &Connection) {
        db.execute_batch(
            r#"CREATE TABLE "_ankurah_meta" ("key", "value");
            INSERT INTO "_ankurah_meta" VALUES ('protocol_version', '1');
            CREATE TABLE "_ankurah_event" ("id", "entity_id", "body", "parent", "attestations");
            CREATE TABLE "_ankurah_entity" ("id", "state_buffer", "head", "attestations");
            CREATE TABLE "_ankurah_entity_model" ("entity_id", "model_key");
            CREATE TABLE "_ankurah_sqlite_model_map" ("model_key", "materialization_table_name");
            CREATE TABLE "_ankurah_sqlite_column_map" ("model_key", "property_key", "column_name");"#,
        )
        .unwrap();
        let attestations = bytes(&AttestationSet::new());
        let mut states: Vec<(Id32, BTreeMap<PropertyId, CommittedEntry>)> = Vec::new();
        let mut members: Vec<(Id32, ModelId)> = Vec::new();
        for (id, record, parent, body) in &self.events {
            db.execute(
                r#"INSERT INTO "_ankurah_event" VALUES (?, ?, ?, ?, ?)"#,
                params![id.to_base64(), record.to_base64(), bytes(body), parent.to_json(), attestations],
            )
            .unwrap();
            let nth = states.iter().position(|(of, _)| of == record).unwrap_or_else(|| {
                states.push((*record, BTreeMap::new()));
                states.len() - 1
            });
            let state = &mut states[nth].1;
            for operation in body.operations() {
                match operation {
                    Operation::Membership(Membership::Add(component)) => members.push((*record, *component)),
                    Operation::Backend { operations, .. } => {
                        for (property, value) in operations.iter().flat_map(|op| decode_lww_diff(&op.diff).unwrap()) {
                            let rank = WriteRank { generation: parent.child_generation(), event_id: *id };
                            let before = state.get(&property).map(|entry| (entry.rank.generation, entry.rank.event_id));
                            if before <= Some((rank.generation, rank.event_id)) {
                                state.insert(property, CommittedEntry { value, rank });
                            }
                        }
                    }
                }
            }
        }
        for (record, state) in states {
            let state: LwwState = state.into_iter().collect();
            let buffers: StateBuffers = vec![("lww".into(), encode_lww_state(&state))];
            db.execute(
                r#"INSERT INTO "_ankurah_entity" VALUES (?, ?, ?, ?)"#,
                params![record.to_base64(), bytes(&buffers), self.head(&record).to_json(), attestations],
            )
            .unwrap();
        }
        members.sort();
        members.dedup();
        for (record, component) in members {
            db.execute(
                r#"INSERT INTO "_ankurah_entity_model" VALUES (?, ?)"#,
                params![record.to_base64(), bytes(&component)],
            )
            .unwrap();
        }
    }
}

fn operations(components: &[ModelId], values: Values) -> Vec<Operation> {
    let mut changes: LwwChanges = values.to_vec();
    changes.sort_by_key(|(property, _)| *property);
    let diff = bytes(&LwwDiff { version: LWW_DIFF_VERSION, data: bytes(&changes) });
    let written = Operation::Backend { backend: "lww".into(), operations: vec![BackendOperation { diff }] };
    let added = components.iter().map(|component| Operation::Membership(Membership::Add(*component)));
    std::iter::once(written).chain(added).collect()
}

pub fn bytes<T: Serialize>(shape: &T) -> Vec<u8> {
    bincode::serialize(shape).unwrap()
}

pub fn encode_lww_state(state: &LwwState) -> Vec<u8> {
    [vec![LWW_STATE_VERSION], bytes(state)].concat()
}
