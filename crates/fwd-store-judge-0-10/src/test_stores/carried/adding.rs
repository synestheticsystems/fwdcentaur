//! What a store gets besides when it is carried over, as the tests of the comparison have it.

use sha2::{Digest, Sha256};

use super::carrying::{definition, Carrying};
use super::{commons, commons_component, creation, own_property, partner, text_written, Events};
use crate::store::{
    BuiltInComponent, BuiltInProperty, Component, Entries, Event, Id, Operation, Origin, Property, Value,
};

/// The id made up for what is added for the old record `of`.
pub fn added(what: &str, of: Id) -> Id {
    Id(Sha256::digest([what.as_bytes(), &of.0].concat()).into())
}

fn text(text: &str) -> Option<Value> {
    Some(Value::Text(text.to_owned()))
}

fn reference(id: Id) -> Option<Value> {
    Some(Value::Reference(id))
}

impl Carrying<'_> {
    /// Adds the mark's definition where the old store has none, a former id for each record that is of a project,
    /// and for each hold its comment and the event that puts the task on hold.
    pub fn add_to(&self, new: &mut Events) {
        let time = self.old.events.iter().map(|event| event.timestamp).max().unwrap();
        let mark = self.mark(new, time);
        self.add_former_ids(new, time);
        self.add_holds(new, time, mark);
    }

    /// The mark's component and its property.
    fn mark(&self, new: &mut Events, time: u64) -> (Id, Id) {
        if let Some(mark) = self.old.catalog.labelled("migrated").next() {
            return (partner(mark), partner(self.old.catalog.property_of(mark, "migration").unwrap()));
        }
        let nobody = Id([0; 32]);
        let [component, property, declaration] =
            ["component", "property", "declaration"].map(|part| added(&format!("the mark's {part}"), nobody));
        let words = |words: &[(BuiltInProperty, &str)]| words.iter().map(|(key, word)| (*key, text(word))).collect();
        let mut of_property: std::collections::BTreeMap<_, _> = words(&[
            (BuiltInProperty::Name, "migration"),
            (BuiltInProperty::Backend, "lww"),
            (BuiltInProperty::ValueType, "string"),
        ]);
        of_property.insert(BuiltInProperty::MintedFor, reference(component));
        let of_component = words(&[(BuiltInProperty::Label, "migrated"), (BuiltInProperty::Name, "Migrated")]);
        let of_declaration = [
            (BuiltInProperty::Model, reference(component)),
            (BuiltInProperty::Property, reference(property)),
            (BuiltInProperty::Optional, Some(Value::Bool(false))),
        ]
        .into();
        for (id, kind, entries) in [
            (component, BuiltInComponent::Component, of_component),
            (property, BuiltInComponent::Property, of_property),
            (declaration, BuiltInComponent::Declaration, of_declaration),
        ] {
            new.events.push(Event { timestamp: time, ..definition(id, kind, entries) });
        }
        (component, property)
    }

    fn add_former_ids(&self, new: &mut Events, time: u64) {
        let own = |label: &str| Component::Defined(self.old.catalog.labelled(label).next().unwrap());
        let key = |name| partner(own_property(self.old, "formerid", name));
        for (id, record) in self.old.records.iter().filter(|(id, _)| !self.not_carried.contains(id)) {
            let is_in = |component| record.components.contains(&component);
            if is_in(own("project"))
                || is_in(own("formerid"))
                || record.components.iter().any(|component| matches!(component, Component::BuiltIn(_)))
            {
                continue;
            }
            let mut projects = record
                .state
                .iter()
                .flat_map(|state| &state.values)
                .filter(|(property, _)| self.old.catalog.name_of(**property).ends_with(".project"));
            let project = projects.next().unwrap().1.value.as_ref().and_then(Value::as_reference).unwrap();
            let entries = Entries::from([
                (Property::Defined(key("project")), reference(partner(project))),
                (Property::Defined(key("record")), reference(partner(*id))),
            ]);
            let edit = text_written(key("former"), &id.to_string());
            let Component::Defined(former_id) = own("formerid") else { unreachable!() };
            new.events.push(making(added("former id", *id), time, entries, edit, &[partner(former_id)]));
        }
    }

    fn add_holds(&self, new: &mut Events, time: u64, (mark, migration): (Id, Id)) {
        let of_task = |name| Property::Defined(own_property(self.old, "task", name));
        let of_message = |name| Property::Defined(partner(own_property(self.old, "message", name)));
        let message = partner(self.old.catalog.labelled("message").next().unwrap());
        let placement = partner(self.old.catalog.labelled("placement").next().unwrap());
        for (id, record) in &self.old.records {
            let Some(Value::Text(reason)) = record.value(of_task("hold")) else { continue };
            let state = record.state.as_ref().unwrap();
            let held = self.old.event(state.values[&of_task("hold")].event).unwrap().timestamp;
            let by = record.value(of_task("assignee")).or(record.value(of_task("created_by"))).unwrap();
            let project = record.value(of_task("project")).unwrap();
            let there = |value: &Value| reference(partner(value.as_reference().unwrap()));
            let entries = Entries::from([
                (Property::Defined(partner(own_property(self.old, "placement", "project"))), there(project)),
                (Property::Defined(commons("records.created", "created")), Some(Value::I64(held as i64))),
                (Property::Defined(commons("records.created", "by")), there(by)),
                (of_message("task"), reference(partner(*id))),
                (of_message("priority"), text("next")),
                (of_message("status"), text("active")),
                (of_message("context"), Some(Value::Json(serde_json::json!({ "move": "held" })))),
                (Property::Defined(migration), text("ankurah-0.10/hold-reason")),
                (of_message("anchor"), None),
                (of_message("scope"), None),
                (of_message("decision"), None),
                (Property::Defined(commons("messaging.message", "reply_to")), None),
                (Property::Defined(commons("messaging.message", "thread")), None),
            ]);
            let edit = text_written(commons("messaging.message", "content"), reason);
            let components = [
                message,
                placement,
                commons_component("messaging.message"),
                commons_component("records.created"),
                mark,
            ];
            new.events.push(making(added("comment", *id), held, entries, edit, &components));

            let status = record.value(of_task("status")).and_then(Value::as_text).unwrap();
            if ["open", "in_progress"].contains(&status) {
                let on_hold = Entries::from([(partner_of(of_task("status")), text("on_hold"))]);
                let mut parents: Vec<_> = state.head.iter().map(|(at, event)| (*at, partner(*event))).collect();
                parents.sort_by_key(|(_, event)| *event);
                new.events.push(Event {
                    record: partner(*id),
                    timestamp: time,
                    origin: Origin::Update,
                    parents,
                    operations: vec![Operation::Changes(vec![on_hold])],
                    ..creation(added("status", *id))
                });
            }
        }
    }
}

fn partner_of(property: Property) -> Property {
    match property {
        Property::Defined(id) => Property::Defined(partner(id)),
        Property::BuiltIn(_) => property,
    }
}

/// The creation event of an added record: its values, its text and its memberships.
fn making(id: Id, time: u64, entries: Entries, edit: crate::store::TextChange, components: &[Id]) -> Event {
    let mut operations = vec![Operation::Changes(vec![entries]), Operation::Edits(vec![edit])];
    operations.extend(components.iter().map(|id| Operation::Membership(Component::Defined(*id))));
    Event { timestamp: time, operations, ..creation(id) }
}
