//! The format of Ankurah 0.10.2, which 0.10.3 keeps, read with the types and the readers that 0.10.3 publishes.

use std::collections::BTreeMap;

use ankurah::property::backend::{LWWBackend, PropertyBackend, YrsBackend};
use ankurah::proto::{self, EventBody, EventId, Membership, SystemComponent, SystemProperty};
use ankurah::{ComponentId, PropertyId};
use serde::de::DeserializeOwned;
use serde::Serialize;

use super::{attested, change_entries, decode, state_values, DecodeError, Format, LAST_WRITER_WINS, TEXT};
use crate::store::file::EventRow;
use crate::store::{
    BuiltInComponent, BuiltInProperty, Clock, Component, Entries, Event, Id, Operation, Origin, Property, TextChange,
    Value, Values, Written,
};

pub struct NewFormat;

impl Format for NewFormat {
    fn event(row: &EventRow) -> Result<Event, DecodeError> {
        let id = Id::from_text(&row.id).ok_or(DecodeError::Id)?;
        let record = Id::from_text(&row.record).ok_or(DecodeError::Id)?;
        let event = proto::Event {
            entity_id: ankurah::EntityId::from_bytes(record.0),
            parent: json_as_written(&row.parents)?,
            body: decode::<EventBody>(&row.body)?,
        };
        let operations = event.operations().iter().map(operation).collect::<Result<_, _>>()?;
        Ok(Event {
            id,
            hash: event_id(&event.id()),
            record,
            nonce: *event.nonce(),
            timestamp: event.timestamp(),
            origin: if event.is_entity_create() { Origin::Creation { root: None } } else { Origin::Update },
            parents: clock(&event.parent),
            operations,
            names_author: event.author() != proto::AuthorId::Unknown,
            attested: attested(&row.attestations)?,
        })
    }

    fn clock(text: &str) -> Result<Clock, DecodeError> {
        Ok(clock(&json_as_written(text)?))
    }

    fn values(buffer: &[u8]) -> Result<Values, DecodeError> {
        // The engine's own reader has the last word on whether the buffer is one. It does not hand out
        // the generation of a write, so the entries are read once more by their published types.
        let backend = LWWBackend::from_state_buffer(&buffer.to_vec()).map_err(|_| DecodeError::Shape)?;
        if backend.to_state_buffer().map_err(|_| DecodeError::Shape)? != buffer {
            return Err(DecodeError::NotAsWritten);
        }
        type StoredWritten = (Option<ankurah::Value>, (u32, EventId));
        let stored = decode::<BTreeMap<PropertyId, StoredWritten>>(state_values(buffer)?)?;
        let written = |(property, (stored, (generation, event))): (PropertyId, StoredWritten)| {
            let written = Written { value: stored.map(value).transpose()?, generation, event: event_id(&event) };
            Ok((set_property(property)?, written))
        };
        stored.into_iter().map(written).collect()
    }

    fn texts(buffer: &[u8]) -> Result<BTreeMap<Id, String>, DecodeError> {
        let backend = YrsBackend::from_state_buffer(&buffer.to_vec()).map_err(|_| DecodeError::Shape)?;
        let mut texts = BTreeMap::new();
        for (property, value) in backend.property_values() {
            match (property, value) {
                (PropertyId::EntityId(key), Some(ankurah::Value::String(text))) => {
                    texts.insert(Id(key.to_bytes()), text);
                }
                _ => return Err(DecodeError::Shape),
            }
        }
        Ok(texts)
    }

    fn component(key: &[u8]) -> Result<Component, DecodeError> {
        Ok(component(decode(key)?))
    }
}

/// A property as the engine's map of columns names it; `None` for the id of the record itself.
pub fn property_of_column(key: &str) -> Result<Option<Property>, DecodeError> {
    match json_as_written(key)? {
        PropertyId::Id => Ok(None),
        property => set_property(property).map(Some),
    }
}

/// What `text` says as JSON, which must be the text that writing it again gives.
fn json_as_written<T: Serialize + DeserializeOwned>(text: &str) -> Result<T, DecodeError> {
    let read: T = serde_json::from_str(text).map_err(|_| DecodeError::Shape)?;
    if serde_json::to_string(&read).map_err(|_| DecodeError::Shape)? != text {
        return Err(DecodeError::NotAsWritten);
    }
    Ok(read)
}

fn clock(clock: &proto::Clock) -> Clock {
    clock.entries().iter().map(|(generation, event)| (*generation, event_id(event))).collect()
}

fn event_id(id: &EventId) -> Id {
    Id(id.clone().to_bytes())
}

fn operation(operation: &proto::Operation) -> Result<Operation, DecodeError> {
    match operation {
        proto::Operation::Membership(Membership::Add(added)) => Ok(Operation::Membership(component(*added))),
        proto::Operation::Backend { backend, operations } => match backend.as_str() {
            LAST_WRITER_WINS => {
                Ok(Operation::Changes(operations.iter().map(|change| entries(&change.diff)).collect::<Result<_, _>>()?))
            }
            TEXT => {
                let change = |change: &proto::BackendOperation| TextChange::read(change.diff.clone());
                Ok(Operation::Edits(operations.iter().map(change).collect::<Result<_, _>>()?))
            }
            _ => Err(DecodeError::Backend),
        },
    }
}

fn entries(change: &[u8]) -> Result<Entries, DecodeError> {
    let stored = decode::<BTreeMap<PropertyId, Option<ankurah::Value>>>(&change_entries(change)?)?;
    let entry = |(property, set): (PropertyId, Option<ankurah::Value>)| {
        Ok((set_property(property)?, set.map(value).transpose()?))
    };
    stored.into_iter().map(entry).collect()
}

fn component(component: ComponentId) -> Component {
    match component {
        ComponentId::EntityId(id) => Component::Defined(Id(id.to_bytes())),
        ComponentId::System(built_in) => Component::BuiltIn(match built_in {
            SystemComponent::Model => BuiltInComponent::Component,
            SystemComponent::Property => BuiltInComponent::Property,
            SystemComponent::ModelProperty => BuiltInComponent::Declaration,
        }),
    }
}

/// A property as one that a value is set under, which the record's own id is not.
fn set_property(property: PropertyId) -> Result<Property, DecodeError> {
    let built_in = match property {
        PropertyId::Id => return Err(DecodeError::IdSet),
        PropertyId::EntityId(id) => return Ok(Property::Defined(Id(id.to_bytes()))),
        PropertyId::System(built_in) => built_in,
    };
    Ok(Property::BuiltIn(match built_in {
        SystemProperty::Label => BuiltInProperty::Label,
        SystemProperty::Name => BuiltInProperty::Name,
        SystemProperty::MintedFor => BuiltInProperty::MintedFor,
        SystemProperty::Backend => BuiltInProperty::Backend,
        SystemProperty::ValueType => BuiltInProperty::ValueType,
        SystemProperty::TargetModel => BuiltInProperty::TargetModel,
        SystemProperty::Model => BuiltInProperty::Model,
        SystemProperty::Property => BuiltInProperty::Property,
        SystemProperty::Optional => BuiltInProperty::Optional,
    }))
}

fn value(stored: ankurah::Value) -> Result<Value, DecodeError> {
    Ok(match stored {
        ankurah::Value::I16(number) => Value::I16(number),
        ankurah::Value::I32(number) => Value::I32(number),
        ankurah::Value::I64(number) => Value::I64(number),
        ankurah::Value::F64(number) => Value::F64(number.to_bits()),
        ankurah::Value::Bool(truth) => Value::Bool(truth),
        ankurah::Value::String(text) => Value::Text(text),
        ankurah::Value::Ref(id) => Value::Reference(Id(id.to_bytes())),
        ankurah::Value::Object(bytes) => Value::Object(bytes),
        ankurah::Value::Binary(bytes) => Value::Binary(bytes),
        ankurah::Value::Json(json) => Value::Json(json),
        ankurah::Value::LocalRef { .. } | ankurah::Value::StreamRef { .. } => return Err(DecodeError::Reference),
    })
}

#[cfg(test)]
mod writing;
#[cfg(test)]
pub use writing::column_key;
