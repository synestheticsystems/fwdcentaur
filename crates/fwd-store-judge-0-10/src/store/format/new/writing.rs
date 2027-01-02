//! Writes the format of Ankurah 0.10.2, which 0.10.3 keeps, with the types that 0.10.3 publishes.

use std::collections::BTreeMap;

use ankurah::proto::{
    AuthorId, BackendOperation, Clock, Event, EventBody, EventId, Membership, Operation, OperationSet, SystemComponent,
    SystemProperty,
};
use ankurah::{ComponentId, EntityId, PropertyId};

use super::super::writing::{change_of, nothing_attested, state_of, Writing};
use super::super::{encode, LAST_WRITER_WINS, TEXT};
use super::NewFormat;
use crate::store::{
    self, BuiltInComponent, BuiltInProperty, Component, EventRow, Id, Origin, Property, Value, Values, Written,
};

impl Writing for NewFormat {
    fn event_row(event: &store::Event) -> EventRow {
        let (nonce, timestamp, author) = (event.nonce, event.timestamp, AuthorId::Unknown);
        let operations = OperationSet(event.operations.iter().map(operation).collect());
        let event = match event.origin {
            Origin::Creation { .. } => Event::genesis_from_parts(nonce, timestamp, author, operations),
            Origin::Update => Event {
                entity_id: entity(event.record),
                parent: clock(&event.parents),
                body: EventBody::Update { nonce, timestamp, author, operations },
            },
        };
        EventRow {
            id: event.id().to_base64(),
            record: event.entity_id.to_base64(),
            body: encode(&event.body).unwrap(),
            parents: serde_json::to_string(&event.parent).unwrap(),
            attestations: nothing_attested(),
        }
    }

    fn values_buffer(values: &Values) -> Vec<u8> {
        let stored = |(property, written): (&Property, &Written)| {
            let writer = (written.generation, EventId::from_bytes(written.event.0));
            (property_id(*property), (written.value.as_ref().map(value), writer))
        };
        state_of(&values.iter().map(stored).collect::<BTreeMap<_, _>>())
    }

    fn component_key(component: Component) -> Vec<u8> {
        encode(&component_id(component)).unwrap()
    }
}

fn entity(id: Id) -> EntityId {
    EntityId::from_bytes(id.0)
}

fn clock(clock: &store::Clock) -> Clock {
    let entries = clock.iter().map(|(generation, event)| (*generation, EventId::from_bytes(event.0)));
    Clock::new(entries.collect::<Vec<_>>()).unwrap()
}

fn operation(operation: &store::Operation) -> Operation {
    let batch = |backend: &str, changes: Vec<Vec<u8>>| Operation::Backend {
        backend: backend.to_owned(),
        operations: changes.into_iter().map(|diff| BackendOperation { diff }).collect(),
    };
    match operation {
        store::Operation::Membership(added) => Operation::Membership(Membership::Add(component_id(*added))),
        store::Operation::Changes(changes) => {
            let entry =
                |(property, set): (&Property, &Option<Value>)| (property_id(*property), set.as_ref().map(value));
            let change = |entries: &store::Entries| change_of(&entries.iter().map(entry).collect::<BTreeMap<_, _>>());
            batch(LAST_WRITER_WINS, changes.iter().map(change).collect())
        }
        store::Operation::Edits(edits) => batch(TEXT, edits.iter().map(|edit| edit.bytes.clone()).collect()),
    }
}

fn component_id(component: Component) -> ComponentId {
    match component {
        Component::Defined(id) => ComponentId::EntityId(entity(id)),
        Component::BuiltIn(built_in) => ComponentId::System(match built_in {
            BuiltInComponent::System => panic!("the new format has no component of the system root"),
            BuiltInComponent::Component => SystemComponent::Model,
            BuiltInComponent::Property => SystemComponent::Property,
            BuiltInComponent::Declaration => SystemComponent::ModelProperty,
        }),
    }
}

fn property_id(property: Property) -> PropertyId {
    match property {
        Property::Defined(id) => PropertyId::EntityId(entity(id)),
        Property::BuiltIn(built_in) => PropertyId::System(match built_in {
            BuiltInProperty::Item => panic!("the new format has no item of the system root"),
            BuiltInProperty::Label => SystemProperty::Label,
            BuiltInProperty::Name => SystemProperty::Name,
            BuiltInProperty::MintedFor => SystemProperty::MintedFor,
            BuiltInProperty::Backend => SystemProperty::Backend,
            BuiltInProperty::ValueType => SystemProperty::ValueType,
            BuiltInProperty::TargetModel => SystemProperty::TargetModel,
            BuiltInProperty::Model => SystemProperty::Model,
            BuiltInProperty::Property => SystemProperty::Property,
            BuiltInProperty::Optional => SystemProperty::Optional,
        }),
    }
}

fn value(value: &Value) -> ankurah::Value {
    match value {
        Value::I16(number) => ankurah::Value::I16(*number),
        Value::I32(number) => ankurah::Value::I32(*number),
        Value::I64(number) => ankurah::Value::I64(*number),
        Value::F64(bits) => ankurah::Value::F64(f64::from_bits(*bits)),
        Value::Bool(truth) => ankurah::Value::Bool(*truth),
        Value::Text(text) => ankurah::Value::String(text.clone()),
        Value::Reference(id) => ankurah::Value::Ref(entity(*id)),
        Value::Object(bytes) => ankurah::Value::Object(bytes.clone()),
        Value::Binary(bytes) => ankurah::Value::Binary(bytes.clone()),
        Value::Json(json) => ankurah::Value::Json(json.clone()),
    }
}

/// A property as the engine's map of columns names it.
pub fn column_key(property: Property) -> String {
    serde_json::to_string(&property_id(property)).unwrap()
}
