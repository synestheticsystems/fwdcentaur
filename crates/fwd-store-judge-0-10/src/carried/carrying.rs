//! The rules that a store is carried over by, as the tests of the comparison have them.

use std::collections::{BTreeMap, BTreeSet};

use sha2::{Digest, Sha256};

use super::{creation, general, own_property, partner, rewrite, sorted, Events, Rows, TABLE};
use crate::definitions::{Kind, GENERAL};
use crate::store::{
    BuiltInComponent, BuiltInProperty, Component, Entries, Event, Id, Operation, Origin, Property, Store, TextChange,
    Value,
};

/// fwd's properties that moved, each with the name of the general one it became.
const MOVED: [(&str, &str, &str); 8] = [
    ("task", "title", "title"),
    ("scope", "title", "title"),
    ("decision", "title", "title"),
    ("task", "what", "description"),
    ("task", "why", "reason"),
    ("task", "done_when", "criteria"),
    ("task", "priority", "priority"),
    ("task", "labels", "labels"),
];

pub struct Carrying<'a> {
    old: &'a Store,
    left: BTreeSet<Id>,
    /// What each key and each reference to a definition becomes where it is not the partner.
    definitions: BTreeMap<Id, Id>,
    /// The old component by its id, with the general ones it brings.
    brings: BTreeMap<Id, Vec<&'static str>>,
    description: Id,
}

impl<'a> Carrying<'a> {
    pub fn of(old: &'a Store) -> Self {
        let mut left = BTreeSet::new();
        let mut definitions = BTreeMap::new();
        for line in TABLE.lines() {
            left.insert(line.old_id);
            definitions.extend(line.new_id.map(|new| (line.old_id, new)));
        }
        for (label, name, general_name) in MOVED {
            let property = own_property(old, label, name);
            definitions.insert(property, general(general_name).1);
            left.insert(property);
            let declarations = old.catalog.declarations.iter();
            left.extend(declarations.filter(|(_, declares)| declares.property == Some(property)).map(|(id, _)| *id));
        }
        let undone = Property::Defined(own_property(old, "sessionconversation", "undone"));
        for (id, record) in &old.records {
            let root = record.components.contains(&Component::BuiltIn(BuiltInComponent::System));
            if root || record.value(undone).is_some() {
                left.insert(*id);
            }
        }
        let labelled = |label| old.catalog.labelled(label).next().unwrap();
        let brings = BTreeMap::from([
            (labelled("task"), vec!["title", "description", "reason", "criteria", "priority", "labels"]),
            (labelled("scope"), vec!["title"]),
            (labelled("decision"), vec!["title"]),
            (labelled("cognition.intention"), vec!["title", "description"]),
        ]);
        let description = own_property(old, "cognition.intention", "description");
        Self { old, left, definitions, brings, description }
    }

    pub fn events(&self) -> Events {
        let mut events = self.minted();
        let minted: Vec<Id> = events.iter().map(|event| event.record).collect();
        let mut descriptions: BTreeMap<Id, yrs::Doc> = BTreeMap::new();
        for record in self.old.records.values() {
            for event in self.old.events_of(record).filter(|event| !self.left.contains(&event.record)) {
                events.push(self.event(event, &mut descriptions));
            }
        }
        let table = |(component, table): (&Component, &Rows)| {
            let carried = table.ids.iter().filter(|id| !self.left.contains(id)).map(|id| partner(*id));
            let ids = minted.iter().copied().chain(carried).collect();
            Some((self.component(*component)?, ids))
        };
        Events { events, order: self.old.tables.iter().filter_map(table).collect() }
    }

    fn definition(&self, old: Id) -> Id {
        self.definitions.get(&old).copied().unwrap_or_else(|| partner(old))
    }

    fn component(&self, old: Component) -> Option<Component> {
        match old {
            Component::BuiltIn(BuiltInComponent::System) => None,
            Component::BuiltIn(_) => Some(old),
            Component::Defined(id) => Some(Component::Defined(self.definition(id))),
        }
    }

    fn event(&self, old: &Event, descriptions: &mut BTreeMap<Id, yrs::Doc>) -> Event {
        let mut operations = Vec::new();
        for operation in &old.operations {
            match operation {
                Operation::Membership(component) => {
                    operations.push(Operation::Membership(self.component(*component).unwrap()));
                    let Component::Defined(id) = component else { continue };
                    let brought = self.brings.get(id).into_iter().flatten();
                    operations.extend(brought.map(|name| Operation::Membership(Component::Defined(general(name).0))));
                }
                Operation::Changes(changes) => {
                    let mut description = None;
                    let mut kept = Vec::new();
                    for entries in changes {
                        let mut entries = entries.clone();
                        description = entries.remove(&Property::Defined(self.description)).or(description);
                        if !entries.is_empty() {
                            kept.push(self.entries(old, &entries));
                        }
                    }
                    if !kept.is_empty() {
                        operations.push(Operation::Changes(kept));
                    }
                    let document = descriptions.entry(old.record).or_insert_with(|| yrs::Doc::with_client_id(1));
                    let text =
                        description.map(|value| value.as_ref().and_then(Value::as_text).unwrap_or_default().to_owned());
                    operations.extend(
                        text.and_then(|text| rewrite(document, &text)).map(|edit| Operation::Edits(vec![edit])),
                    );
                }
                Operation::Edits(edits) => {
                    operations.push(Operation::Edits(edits.iter().map(|edit| self.rekeyed(edit)).collect()));
                }
            }
        }
        Event {
            id: partner(old.id),
            hash: partner(old.id),
            record: partner(old.record),
            parents: sorted(old.parents.iter().map(|(generation, id)| (*generation, partner(*id))).collect()),
            origin: if old.is_creation() { Origin::Creation { root: None } } else { Origin::Update },
            operations,
            ..old.clone()
        }
    }

    fn entries(&self, event: &Event, entries: &Entries) -> Entries {
        let entry = |(property, value): (&Property, &Option<Value>)| match property {
            Property::BuiltIn(_) => {
                let value = value.as_ref().map(|value| match value {
                    Value::Reference(id) => Value::Reference(self.definition(*id)),
                    _ => value.clone(),
                });
                (*property, value)
            }
            Property::Defined(id) => {
                let value = value.as_ref().map(|value| self.value(event, *id, value));
                (Property::Defined(self.definition(*id)), value)
            }
        };
        entries.iter().map(entry).collect()
    }

    fn value(&self, event: &Event, property: Id, value: &Value) -> Value {
        let name = self.old.catalog.name_of(Property::Defined(property));
        match value {
            Value::Reference(id) => Value::Reference(self.record(*id)),
            Value::Json(json) => Value::Json(self.json(json)),
            Value::Text(text) if name == "principal.serves" => {
                Value::Text(self.json(&serde_json::from_str(text).unwrap()).to_string())
            }
            Value::Text(_) if name == "codeanchor.anchor_key" => Value::Text(self.anchor_key(event)),
            _ => value.clone(),
        }
    }

    fn record(&self, id: Id) -> Id {
        if self.old.records.contains_key(&id) {
            partner(id)
        } else {
            id
        }
    }

    fn json(&self, json: &serde_json::Value) -> serde_json::Value {
        match json {
            serde_json::Value::String(text) => match Id::from_text(text) {
                Some(id) => self.record(id).to_string().into(),
                None => json.clone(),
            },
            serde_json::Value::Array(items) => items.iter().map(|item| self.json(item)).collect(),
            serde_json::Value::Object(members) => {
                members.iter().map(|(key, member)| (key.clone(), self.json(member))).collect()
            }
            _ => json.clone(),
        }
    }

    /// The fixture's anchors keep the values their keys are made of, so what stands at present is what
    /// stood when a key was set.
    fn anchor_key(&self, event: &Event) -> String {
        let record = &self.old.records[&event.record];
        let value = |name| record.value(Property::Defined(own_property(self.old, "codeanchor", name)));
        let text = |name| value(name).and_then(Value::as_text).unwrap();
        let number = |name| match value(name) {
            Some(Value::I64(number)) => *number,
            _ => panic!("an anchor of the fixture has no {name}"),
        };
        let lines = match value("whole_file") {
            Some(Value::Bool(true)) => String::new(),
            _ => format!("{}-{}", number("start_line"), number("end_line")),
        };
        let repository = partner(value("repo").and_then(Value::as_reference).unwrap());
        let parts = format!("{repository}\0{}\0{}\0{lines}\0", text("path"), text("basis_blob"));
        let digits: String = Sha256::digest(parts).iter().map(|byte| format!("{byte:02x}")).collect();
        format!("fwd-anchor:1:{digits}")
    }

    /// The same edit under the new key. Its bytes hold the key as text, and every key is of one length.
    fn rekeyed(&self, change: &TextChange) -> TextChange {
        let mut bytes = change.bytes.clone();
        for key in change.edit.keys() {
            let (key, new) = (key.to_string(), self.definition(key).to_string());
            let at = bytes.windows(key.len()).position(|window| window == key.as_bytes()).unwrap();
            bytes[at..at + key.len()].copy_from_slice(new.as_bytes());
        }
        TextChange::read(bytes).unwrap()
    }

    /// Every definition of the Commons' mint that the old store had one of, and the general ones.
    fn minted(&self) -> Vec<Event> {
        let mut events = Vec::new();
        for line in TABLE.lines().iter().filter(|line| line.kind != Kind::Edge) {
            let Some(new) = line.new_id else { continue };
            let old = self.old.creation_of(&self.old.records[&line.old_id]).unwrap();
            let mut event = self.event(old, &mut BTreeMap::new());
            (event.id, event.hash, event.record) = (new, new, new);
            for entries in event.operations.iter_mut().filter_map(|operation| match operation {
                Operation::Changes(changes) => Some(changes.iter_mut().flatten()),
                _ => None,
            }) {
                for (property, value) in entries {
                    if let (Property::BuiltIn(BuiltInProperty::Label), Some(Value::Text(label))) = (property, value) {
                        *label = match label.as_str() {
                            "work.scope" => "org.ankurah.commons.scopes.scope".to_owned(),
                            label => format!("org.ankurah.commons.{label}"),
                        };
                    }
                }
            }
            if !GENERAL.iter().any(|general| general.ids().contains(&new)) {
                events.push(event);
            }
        }
        for general in GENERAL.iter() {
            let text = |text: &str| Some(Value::Text(text.to_owned()));
            events.push(definition(
                general.component,
                BuiltInComponent::Component,
                [(BuiltInProperty::Label, text(general.label)), (BuiltInProperty::Name, text("a component"))].into(),
            ));
            events.push(definition(
                general.property,
                BuiltInComponent::Property,
                [
                    (BuiltInProperty::Name, text(general.name)),
                    (BuiltInProperty::Backend, text(general.backend)),
                    (BuiltInProperty::ValueType, text(general.value_type)),
                    (BuiltInProperty::MintedFor, Some(Value::Reference(general.component))),
                ]
                .into(),
            ));
            events.push(definition(
                general.declaration,
                BuiltInComponent::Declaration,
                [
                    (BuiltInProperty::Model, Some(Value::Reference(general.component))),
                    (BuiltInProperty::Property, Some(Value::Reference(general.property))),
                ]
                .into(),
            ));
        }
        for event in &mut events {
            event.nonce = partner(event.id).0;
        }
        events
    }
}

fn definition(id: Id, kind: BuiltInComponent, entries: BTreeMap<BuiltInProperty, Option<Value>>) -> Event {
    let entries = entries.into_iter().map(|(property, value)| (Property::BuiltIn(property), value)).collect();
    Event {
        operations: vec![Operation::Changes(vec![entries]), Operation::Membership(Component::BuiltIn(kind))],
        ..creation(id)
    }
}
