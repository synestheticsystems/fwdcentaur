//! The rules that a store is carried over by, as the tests of the comparison have them.

use std::collections::{BTreeMap, BTreeSet};

use sha2::{Digest, Sha256};

use super::{
    commons, commons_component, creation, general, own_property, partner, rewrite, sorted, ComponentTable, Events,
    TABLE,
};
use crate::definitions::{Kind, GENERAL};
use crate::store::{
    BuiltInComponent, BuiltInProperty, Component, Entries, Event, Id, Operation, Origin, Property, Store, TextChange,
    Value,
};

/// fwd's properties that moved to a general component, each with the name of the one it became.
const TO_GENERAL: [(&str, &str, &str); 8] = [
    ("task", "title", "title"),
    ("scope", "title", "title"),
    ("decision", "title", "title"),
    ("task", "what", "description"),
    ("task", "why", "reason"),
    ("task", "done_when", "criteria"),
    ("task", "priority", "priority"),
    ("task", "labels", "labels"),
];

/// A message's that moved to a component the old store had already, by the old label of it.
const OF_A_MESSAGE: [(&str, &str, &str); 9] = [
    ("author", "records.created", "by"),
    ("created", "records.created", "created"),
    ("content", "messaging.message", "content"),
    ("reply_to", "messaging.message", "reply_to"),
    ("thread", "messaging.message", "thread"),
    ("edited", "records.edited", "edited"),
    ("edited_by", "records.edited", "by"),
    ("resolved", "records.closed", "closed"),
    ("resolved_by", "records.closed", "by"),
];

pub struct Carrying<'a> {
    pub(super) old: &'a Store,
    pub(super) not_carried: BTreeSet<Id>,
    /// What each key and each reference to a definition becomes where it is not the partner.
    definitions: BTreeMap<Id, Id>,
    /// The old component by its id, with the new ones it brings.
    brings: BTreeMap<Id, Vec<Id>>,
    description: Id,
}

impl<'a> Carrying<'a> {
    pub fn of(old: &'a Store) -> Self {
        let mut not_carried = BTreeSet::new();
        let mut definitions = BTreeMap::new();
        for line in TABLE.lines() {
            not_carried.insert(line.old_id);
            definitions.extend(line.new_id.map(|new| (line.old_id, new)));
        }
        let general_moves = TO_GENERAL.map(|(label, name, now)| (label, name, general(now).1));
        let message_moves = OF_A_MESSAGE.map(|(name, label, now)| ("message", name, commons(label, now)));
        let placed = ("message", "project", partner(own_property(old, "placement", "project")));
        for (label, name, now) in general_moves.into_iter().chain(message_moves).chain([placed]) {
            let property = own_property(old, label, name);
            definitions.insert(property, now);
            not_carried.insert(property);
            let component = old.catalog.properties[&property].component;
            let declarations = old
                .catalog
                .declarations
                .iter()
                .filter(|(_, declares)| declares.property == Some(property) && declares.component == component);
            not_carried.extend(declarations.map(|(id, _)| *id));
        }
        let conversations = Component::Defined(old.catalog.labelled("sessionconversation").next().unwrap());
        let undone = Property::Defined(own_property(old, "sessionconversation", "undone"));
        for (id, record) in &old.records {
            let root = record.components.contains(&Component::BuiltIn(BuiltInComponent::System));
            let conversation = record.components.contains(&conversations);
            if root || (conversation && record.value(undone).is_some()) {
                not_carried.insert(*id);
            }
        }
        let labelled = |label| old.catalog.labelled(label).next().unwrap();
        let general = |names: &[&str]| names.iter().map(|name| general(name).0).collect();
        let of_a_message = vec![
            partner(labelled("placement")),
            commons_component("messaging.message"),
            commons_component("records.created"),
        ];
        let brings = BTreeMap::from([
            (labelled("task"), general(&["title", "description", "reason", "criteria", "priority", "labels"])),
            (labelled("scope"), general(&["title"])),
            (labelled("decision"), general(&["title"])),
            (labelled("cognition.intention"), general(&["title", "description"])),
            (labelled("message"), of_a_message),
        ]);
        let description = own_property(old, "cognition.intention", "description");
        Self { old, not_carried, definitions, brings, description }
    }

    pub fn events(&self) -> Events {
        let mut events = self.minted();
        let minted: Vec<Id> = events.iter().map(|event| event.record).collect();
        let mut descriptions: BTreeMap<Id, yrs::Doc> = BTreeMap::new();
        for record in self.old.records.values() {
            for event in self.old.events_of(record).filter(|event| !self.not_carried.contains(&event.record)) {
                events.push(self.event(event, &mut descriptions));
            }
        }
        let table = |(component, table): (&Component, &ComponentTable)| {
            let carried = table.ids.iter().filter(|id| !self.not_carried.contains(id)).map(|id| partner(*id));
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
                    operations.extend(brought.map(|id| Operation::Membership(Component::Defined(*id))));
                }
                Operation::Changes(changes) => {
                    let mut description = None;
                    let mut kept = Vec::new();
                    for entries in changes {
                        let mut entries = self.without_what_never_happened(old, entries);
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
        for (time, _, component) in self.happenings() {
            if self.sets(old, time) && !self.has_happened_before(old, time) {
                operations.push(Operation::Membership(Component::Defined(component)));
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
        let mut new: Entries = entries.iter().map(entry).collect();
        let resolved = Property::Defined(own_property(self.old, "message", "resolved"));
        if let Some(time) = entries.get(&resolved) {
            let outcome = time.as_ref().map(|_| Value::Text("resolved".to_owned()));
            new.insert(Property::Defined(commons("records.closed", "outcome")), outcome);
        }
        new
    }

    /// What can happen to a message: the old property that says when, the one that says who did it, and the
    /// component that the message is in since.
    fn happenings(&self) -> [(Property, Property, Id); 2] {
        let old = |name| Property::Defined(own_property(self.old, "message", name));
        [
            (old("edited"), old("edited_by"), commons_component("records.edited")),
            (old("resolved"), old("resolved_by"), commons_component("records.closed")),
        ]
    }

    fn sets(&self, event: &Event, property: Property) -> bool {
        event.entries().any(|(set, value)| *set == property && value.is_some())
    }

    fn has_happened_before(&self, event: &Event, time: Property) -> bool {
        let mut parents = event.parents.iter().map(|(_, parent)| self.old.event(*parent).unwrap());
        parents.any(|parent| self.sets(parent, time) || self.has_happened_before(parent, time))
    }

    fn without_what_never_happened(&self, event: &Event, entries: &Entries) -> Entries {
        let mut kept = entries.clone();
        for (time, by, _) in self.happenings() {
            if !self.sets(event, time) && !self.has_happened_before(event, time) {
                kept.retain(|property, value| value.is_some() || ![time, by].contains(property));
            }
        }
        kept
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

    /// The key of the anchor as it stands after `event`. No two events of an anchor stand side by side, so that is
    /// what its events up to this one give.
    fn anchor_key(&self, event: &Event) -> String {
        let events = self.old.events_of(&self.old.records[&event.record]);
        let until = events.take_while(|other| other.generation() <= event.generation());
        let values: BTreeMap<&Property, &Option<Value>> = until.flat_map(Event::entries).collect();
        let value = |name| values.get(&Property::Defined(own_property(self.old, "codeanchor", name)))?.as_ref();
        let text = |name| value(name).and_then(Value::as_text).unwrap();
        let number = |name| match value(name) {
            Some(Value::I64(number)) => *number,
            _ => panic!("an anchor of the fixture has no {name}"),
        };
        let lines = match value("whole_file") {
            Some(Value::Bool(true)) => String::new(),
            _ => format!("{}-{}", number("start_line"), number("end_line")),
        };
        let repository = self.record(value("repo").and_then(Value::as_reference).unwrap());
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

pub(super) fn definition(id: Id, kind: BuiltInComponent, entries: BTreeMap<BuiltInProperty, Option<Value>>) -> Event {
    let entries = entries.into_iter().map(|(property, value)| (Property::BuiltIn(property), value)).collect();
    Event {
        operations: vec![Operation::Changes(vec![entries]), Operation::Membership(Component::BuiltIn(kind))],
        ..creation(id)
    }
}
