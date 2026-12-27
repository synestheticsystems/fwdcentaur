//! Stores written row by row through the shapes, for tests of what no build of fwd writes.

use std::collections::{BTreeMap, HashMap};

use ankurah::core::property::backend::{PropertyBackend, YrsBackend};
use rusqlite::{params, Connection};
use serde::Serialize;
use tempfile::TempDir;
use yrs::updates::decoder::Decode;
use yrs::{Doc, ReadTxn, StateVector, Transact, Update};

use super::shapes::*;
use super::store::OldStore;
use super::survey::{Survey, SurveyError};

pub type Values<'a> = &'a [(PropertyId, Option<Value>)];

/// The events of a store, from which its other rows are worked out as Ankurah works them out.
pub struct Made {
    pub root: Id32,
    /// Who the events written from now on say wrote them.
    pub author: AuthorId,
    /// What the events written from now on are attested with.
    pub attestations: AttestationSet,
    /// The time that the events written from now on bear, in place of one that none before had.
    pub time: Option<u64>,
    /// Each with the record it is of, in the order they are written.
    events: Vec<(Id32, Id32, Clock, EventBody, AttestationSet)>,
}

impl Made {
    /// A store that holds a system root and nothing else.
    pub fn with_a_root() -> Self {
        let (author, attestations) = (AuthorId::Unknown, AttestationSet::new());
        let mut made = Self { root: Id32([0; 32]), author, attestations, time: None, events: Vec::new() };
        let item = (PropertyId::System(SystemProperty::Item), Some(Value::String("root".into())));
        made.root = made.create(None, operations(&[ModelId::System(SystemModel::System)], &[item]));
        made
    }

    /// The store of `survey`, to which events can be added.
    pub fn of(survey: &Survey) -> Self {
        let root = survey.records.iter().find(|record| record.system_model() == Some(SystemModel::System)).unwrap();
        let mut events: Vec<_> = survey.records.iter().flat_map(|record| &record.events).cloned().collect();
        events.sort_by_key(|event| event.row);
        let events = events.into_iter().map(|e| (e.id, e.entity_id, e.parent, e.body, e.attestations)).collect();
        Self { root: root.id, author: AuthorId::Unknown, attestations: AttestationSet::new(), time: None, events }
    }

    /// Takes out every event of the records that `is_out`.
    pub fn take_out(&mut self, is_out: impl Fn(&Id32) -> bool) {
        self.events.retain(|(_, record, ..)| !is_out(record));
    }

    /// A record as one that comes from outside a node, whose creation event names no system root.
    pub fn record_from_outside(&mut self, components: &[ModelId], values: Values) -> Id32 {
        self.create(None, operations(components, values))
    }

    /// A record whose creation event names `root` as the system root.
    pub fn record_of_the_root(&mut self, root: Id32, components: &[ModelId], values: Values) -> Id32 {
        self.create(Some(root), operations(components, values))
    }

    /// A record as a node makes one.
    pub fn record(&mut self, components: &[ModelId], values: Values) -> Id32 {
        self.record_of(operations(components, values))
    }

    /// A record whose creation event holds `operations`.
    pub fn record_of(&mut self, operations: Vec<Operation>) -> Id32 {
        self.create(Some(self.root), operations)
    }

    fn create(&mut self, system: Option<Id32>, operations: Vec<Operation>) -> Id32 {
        let (nonce, timestamp) = self.next();
        let body = EventBody::Genesis { system, nonce, timestamp, author: self.author, operations };
        let parent = Clock::default();
        let id = event_id(&Id32([0; 32]), &parent, &body);
        self.events.push((id, id, parent, body, self.attestations.clone()));
        id
    }

    /// One event more on `record`, after all that it has.
    pub fn update(&mut self, record: Id32, components: &[ModelId], values: Values) -> Id32 {
        self.update_of(record, operations(components, values))
    }

    /// One event more on `record` that holds `operations`, after all that it has.
    pub fn update_of(&mut self, record: Id32, operations: Vec<Operation>) -> Id32 {
        self.follow(self.head(&record), record, operations)
    }

    /// One event more on `record`, whose maker knew of the events of `parent` and of no later one.
    pub fn update_after(&mut self, parent: Clock, record: Id32, components: &[ModelId], values: Values) -> Id32 {
        self.follow(parent, record, operations(components, values))
    }

    /// One event more on `record` that holds `operations`, whose maker knew of the events of `parent` and of no
    /// later one.
    pub fn follow(&mut self, parent: Clock, record: Id32, operations: Vec<Operation>) -> Id32 {
        let (nonce, timestamp) = self.next();
        let body = EventBody::Update { nonce, timestamp, author: self.author, operations };
        let id = event_id(&record, &parent, &body);
        self.events.push((id, record, parent, body, self.attestations.clone()));
        id
    }

    /// Writes `event` into the store a second time.
    pub fn write_again(&mut self, event: Id32) {
        let written = self.events.iter().find(|(id, ..)| *id == event).expect("an event of this store").clone();
        self.events.push(written);
    }

    /// The definition of a component, as a node registers one, with one property, of strings.
    pub fn component(&mut self, label: &str, property: &str) -> (ModelId, PropertyId) {
        let text = |key| (PropertyId::System(key), Some(Value::String(label.into())));
        let defined = [text(SystemProperty::Label), text(SystemProperty::Name)];
        let component = ModelId::EntityId(self.record(&[ModelId::System(SystemModel::Model)], &defined));
        (component, self.property(component, property, "lww", "string"))
    }

    /// The definition of one property more of `component`, and that the component declares it.
    pub fn property(&mut self, component: ModelId, name: &str, backend: &str, value_type: &str) -> PropertyId {
        use SystemProperty::*;
        let ModelId::EntityId(component) = component else { panic!("a component of Ankurah's own") };
        let text = |key, text: &str| (PropertyId::System(key), Some(Value::String(text.into())));
        let reference = |key, id| (PropertyId::System(key), Some(Value::EntityId(id)));
        let defined =
            [text(Name, name), reference(MintedFor, component), text(Backend, backend), text(ValueType, value_type)];
        let property = self.record(&[ModelId::System(SystemModel::Property)], &defined);
        let optional = (PropertyId::System(Optional), Some(Value::Bool(false)));
        let declared = [reference(Model, component), reference(Property, property), optional];
        self.record(&[ModelId::System(SystemModel::ModelProperty)], &declared);
        PropertyId::EntityId(property)
    }

    /// A nonce that no event before had, and a time.
    fn next(&self) -> ([u8; 32], u64) {
        let nth = self.events.len() as u64 + 1;
        let mut nonce = [0; 32];
        nonce[..8].copy_from_slice(&nth.to_le_bytes());
        (nonce, self.time.unwrap_or(nth))
    }

    pub fn head(&self, record: &Id32) -> Clock {
        let of_record = || self.events.iter().filter(|(_, of, ..)| of == record);
        let followed = |id: &Id32| of_record().any(|(_, _, parent, ..)| parent.0.iter().any(|(_, named)| named == id));
        let mut tips: Vec<(u32, Id32)> = of_record()
            .filter(|(id, ..)| !followed(id))
            .map(|(id, _, parent, ..)| (parent.child_generation(), *id))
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

    /// A record's state holds its last-writer-wins values and its texts, and nothing of another backend. The tables have no keys, so that a row can be there twice.
    fn write(&self, db: &Connection) {
        db.execute_batch(
            r#"PRAGMA synchronous = OFF; BEGIN; CREATE TABLE "_ankurah_meta" ("key", "value");
            INSERT INTO "_ankurah_meta" VALUES ('protocol_version', '1');
            CREATE TABLE "_ankurah_event" ("id", "entity_id", "body", "parent", "attestations");
            CREATE TABLE "_ankurah_entity" ("id", "state_buffer", "head", "attestations");
            CREATE TABLE "_ankurah_entity_model" ("entity_id", "model_key");
            CREATE TABLE "_ankurah_sqlite_model_map" ("model_key", "materialization_table_name");
            CREATE TABLE "_ankurah_sqlite_column_map" ("model_key", "property_key", "column_name");"#,
        )
        .unwrap();
        let mut states: Vec<(Id32, BTreeMap<PropertyId, CommittedEntry>, Option<Doc>)> = Vec::new();
        let mut members: Vec<(Id32, ModelId)> = Vec::new();
        for (id, record, parent, body, attestations) in &self.events {
            db.execute(
                r#"INSERT INTO "_ankurah_event" VALUES (?, ?, ?, ?, ?)"#,
                params![id.to_base64(), record.to_base64(), bytes(body), parent.to_json(), bytes(attestations)],
            )
            .unwrap();
            let nth = states.iter().position(|(of, ..)| of == record).unwrap_or_else(|| {
                states.push((*record, BTreeMap::new(), None));
                states.len() - 1
            });
            let (_, state, texts) = &mut states[nth];
            for operation in body.operations() {
                match operation {
                    Operation::Membership(Membership::Add(component)) => members.push((*record, *component)),
                    Operation::Backend { backend, operations } if backend == "yrs" => {
                        for update in operations.iter().filter_map(|op| Update::decode_v2(&op.diff).ok()) {
                            texts.get_or_insert_with(Doc::new).transact_mut().apply_update(update).unwrap();
                        }
                    }
                    Operation::Backend { backend, .. } if backend != "lww" => {}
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
        for (record, state, texts) in states {
            let state: LwwState = state.into_iter().collect();
            let mut buffers: StateBuffers = vec![("lww".into(), encode_lww_state(&state))];
            let whole = |doc: Doc| doc.transact().encode_state_as_update_v2(&StateVector::default());
            buffers.extend(texts.map(|texts| ("yrs".into(), whole(texts))));
            db.execute(
                r#"INSERT INTO "_ankurah_entity" VALUES (?, ?, ?, ?)"#,
                params![
                    record.to_base64(),
                    bytes(&buffers),
                    self.head(&record).to_json(),
                    bytes(&AttestationSet::new())
                ],
            )
            .unwrap();
        }
        // The rows of a table stand in the order of their records' last writes.
        let nth_events = self.events.iter().enumerate();
        let last_writes: HashMap<Id32, usize> = nth_events.map(|(nth, (_, record, ..))| (*record, nth)).collect();
        members.sort_by_key(|(record, component)| (*component, last_writes[record]));
        members.dedup();
        for (nth, members) in members.chunk_by(|(_, first), (_, second)| first == second).enumerate() {
            let table = format!("component {nth}");
            db.execute(&format!(r#"CREATE TABLE "{table}" ("id")"#), []).unwrap();
            let registered = params![bytes(&members[0].1), table];
            db.execute(r#"INSERT INTO "_ankurah_sqlite_model_map" VALUES (?, ?)"#, registered).unwrap();
            let mut row = db.prepare(&format!(r#"INSERT INTO "{table}" VALUES (?)"#)).unwrap();
            members.iter().for_each(|(record, _)| _ = row.execute([record.to_base64()]).unwrap());
        }
        for (record, component) in members {
            db.execute(
                r#"INSERT INTO "_ankurah_entity_model" VALUES (?, ?)"#,
                params![record.to_base64(), bytes(&component)],
            )
            .unwrap();
        }
        db.execute_batch("COMMIT").unwrap();
    }
}

fn operations(components: &[ModelId], values: Values) -> Vec<Operation> {
    // Ankurah writes no change of nothing.
    let written = (!values.is_empty()).then(|| set(values));
    written.into_iter().chain(components.iter().map(|component| add(*component))).collect()
}

/// The one change that writes `values`, in a batch of its own.
pub fn set(values: Values) -> Operation {
    batch("lww", vec![change(values)])
}

/// The last-writer-wins change that writes `values`.
pub fn change(values: Values) -> Vec<u8> {
    let mut changes: LwwChanges = values.to_vec();
    changes.sort_by_key(|(property, _)| *property);
    bytes(&LwwDiff { version: LWW_DIFF_VERSION, data: bytes(&changes) })
}

pub fn batch(backend: &str, changes: Vec<Vec<u8>>) -> Operation {
    let operations = changes.into_iter().map(|diff| BackendOperation { diff }).collect();
    Operation::Backend { backend: backend.into(), operations }
}

/// The change that writes `text` under `property`, as Ankurah wrote it.
pub fn text(property: PropertyId, text: &str) -> Vec<u8> {
    let backend = YrsBackend::new();
    let key = property.to_string().parse().expect("a property is spelled alike in both formats");
    backend.insert(&key, 0, text).unwrap();
    backend.to_operations().unwrap().unwrap().remove(0).diff
}

pub fn add(component: ModelId) -> Operation {
    Operation::Membership(Membership::Add(component))
}

pub fn bytes<T: Serialize>(shape: &T) -> Vec<u8> {
    bincode::serialize(shape).unwrap()
}

pub fn encode_lww_state(state: &LwwState) -> Vec<u8> {
    [vec![LWW_STATE_VERSION], bytes(state)].concat()
}
