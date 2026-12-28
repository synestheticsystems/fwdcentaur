//! Writes the format of Ankurah c8df01cc, in the shapes it is read by.

use super::super::writing::{change_of, clock_text, nothing_attested, state_of, Writing};
use super::*;

impl Writing for OldFormat {
    fn event_row(event: &Event) -> EventRow {
        let (nonce, timestamp, author) = (event.nonce, event.timestamp, StoredAuthor::Unknown);
        let operations = event.operations.iter().map(operation).collect();
        let body = match event.origin {
            Origin::Creation { root } => StoredBody::Creation { root, nonce, timestamp, author, operations },
            Origin::Update => StoredBody::Update { nonce, timestamp, author, operations },
        };
        let id = hash(&body, event.record, &event.parents).unwrap();
        let record = if event.is_creation() { id } else { event.record };
        EventRow {
            id: id.to_string(),
            record: record.to_string(),
            body: encode(&body).unwrap(),
            parents: clock_text(&event.parents),
            attestations: nothing_attested(),
        }
    }

    fn values_buffer(values: &Values) -> Vec<u8> {
        let stored = |(property, written): (&Property, &Written)| -> (StoredProperty, StoredWritten) {
            (stored_property(*property), (written.value.as_ref().map(value), (written.generation, written.event)))
        };
        state_of(&values.iter().map(stored).collect::<BTreeMap<_, _>>())
    }

    fn component_key(component: Component) -> Vec<u8> {
        encode(&stored_component(component)).unwrap()
    }
}

fn operation(operation: &Operation) -> StoredOperation {
    let batch = |backend: &str, changes| StoredOperation::Batch { backend: backend.to_owned(), changes };
    match operation {
        Operation::Membership(component) => {
            StoredOperation::Membership(StoredMembership::Add(stored_component(*component)))
        }
        Operation::Changes(changes) => {
            let entry =
                |(property, set): (&Property, &Option<Value>)| (stored_property(*property), set.as_ref().map(value));
            let change = |entries: &Entries| change_of(&entries.iter().map(entry).collect::<BTreeMap<_, _>>());
            batch(LAST_WRITER_WINS, changes.iter().map(change).collect())
        }
        Operation::Edits(edits) => batch(TEXT, edits.iter().map(|edit| edit.bytes.clone()).collect()),
    }
}

fn stored_component(component: Component) -> StoredComponent {
    match component {
        Component::Defined(id) => StoredComponent::Defined(id),
        Component::BuiltIn(built_in) => StoredComponent::BuiltIn(match built_in {
            BuiltInComponent::System => StoredBuiltInComponent::System,
            BuiltInComponent::Component => StoredBuiltInComponent::Component,
            BuiltInComponent::Property => StoredBuiltInComponent::Property,
            BuiltInComponent::Declaration => StoredBuiltInComponent::Declaration,
        }),
    }
}

fn stored_property(property: Property) -> StoredProperty {
    match property {
        Property::Defined(id) => StoredProperty::Defined(id),
        Property::BuiltIn(built_in) => StoredProperty::BuiltIn(match built_in {
            BuiltInProperty::Item => StoredBuiltInProperty::Item,
            BuiltInProperty::Label => StoredBuiltInProperty::Label,
            BuiltInProperty::Name => StoredBuiltInProperty::Name,
            BuiltInProperty::MintedFor => StoredBuiltInProperty::MintedFor,
            BuiltInProperty::Backend => StoredBuiltInProperty::Backend,
            BuiltInProperty::ValueType => StoredBuiltInProperty::ValueType,
            BuiltInProperty::TargetModel => StoredBuiltInProperty::TargetModel,
            BuiltInProperty::Model => StoredBuiltInProperty::Model,
            BuiltInProperty::Property => StoredBuiltInProperty::Property,
            BuiltInProperty::Optional => StoredBuiltInProperty::Optional,
        }),
    }
}

fn value(value: &Value) -> StoredValue {
    match value {
        Value::I16(number) => StoredValue::I16(*number),
        Value::I32(number) => StoredValue::I32(*number),
        Value::I64(number) => StoredValue::I64(*number),
        Value::F64(bits) => StoredValue::F64(f64::from_bits(*bits)),
        Value::Bool(truth) => StoredValue::Bool(*truth),
        Value::Text(text) => StoredValue::Text(text.clone()),
        Value::Reference(id) => StoredValue::Reference(*id),
        Value::Object(bytes) => StoredValue::Object(bytes.clone()),
        Value::Binary(bytes) => StoredValue::Binary(bytes.clone()),
        Value::Json(json) => StoredValue::Json(serde_json::to_vec(json).unwrap()),
    }
}
