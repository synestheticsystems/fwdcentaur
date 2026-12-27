//! The format of Ankurah c8df01cc, which fwd's stores are in until they are carried over. Nothing
//! published reads it, so its shapes are written out here from that revision's sources: the order of
//! the cases of each enumeration is the number it is stored by.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{attested, change_entries, decode, encode, state_values, DecodeError, Format, LAST_WRITER_WINS, TEXT};
use crate::store::file::EventRow;
use crate::store::{
    BuiltInComponent, BuiltInProperty, Clock, Component, Entries, Event, Id, Operation, Origin, Property, TextChange,
    Texts, Value, Values, Written,
};

/// What each kind of event's hash begins with.
const CREATION_TAG: &[u8] = b"org.ankurah.genesis.v0";
const UPDATE_TAG: &[u8] = b"org.ankurah.event.v0";

#[derive(Serialize, Deserialize)]
pub(super) enum StoredBody {
    Creation {
        root: Option<Id>,
        nonce: [u8; 32],
        timestamp: u64,
        author: StoredAuthor,
        operations: Vec<StoredOperation>,
    },
    Update {
        nonce: [u8; 32],
        timestamp: u64,
        author: StoredAuthor,
        operations: Vec<StoredOperation>,
    },
}

#[derive(Serialize, Deserialize, PartialEq, Debug)]
pub(super) enum StoredAuthor {
    Named(Id),
    Root,
    Unknown,
}

#[derive(Serialize, Deserialize)]
pub(super) enum StoredOperation {
    Batch { backend: String, changes: Vec<Vec<u8>> },
    Membership(StoredMembership),
}

#[derive(Serialize, Deserialize)]
pub(super) enum StoredMembership {
    Add(StoredComponent),
}

#[derive(Serialize, Deserialize, PartialEq, Debug)]
pub(super) enum StoredComponent {
    Defined(Id),
    BuiltIn(StoredBuiltInComponent),
}

#[derive(Serialize, Deserialize, PartialEq, Debug)]
pub(super) enum StoredBuiltInComponent {
    System,
    Component,
    Property,
    Declaration,
}

#[derive(Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(super) enum StoredProperty {
    RecordId,
    Defined(Id),
    BuiltIn(StoredBuiltInProperty),
}

#[derive(Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(super) enum StoredBuiltInProperty {
    Item,
    Label,
    Name,
    MintedFor,
    Backend,
    ValueType,
    TargetModel,
    Model,
    Property,
    Optional,
}

#[derive(Serialize, Deserialize)]
pub(super) enum StoredValue {
    I16(i16),
    I32(i32),
    I64(i64),
    F64(f64),
    Bool(bool),
    Text(String),
    Reference(Id),
    Object(Vec<u8>),
    Binary(Vec<u8>),
    /// The text of the JSON value.
    Json(Vec<u8>),
}

/// A present value, with the generation and the id of the event that wrote it.
type StoredWritten = (Option<StoredValue>, (u32, Id));

pub struct OldFormat;

impl Format for OldFormat {
    fn event(row: &EventRow) -> Result<Event, DecodeError> {
        let id = Id::from_text(&row.id).ok_or(DecodeError::Id)?;
        let record = Id::from_text(&row.record).ok_or(DecodeError::Id)?;
        let parents = Self::clock(&row.parents)?;
        let body = decode::<StoredBody>(&row.body)?;
        let hash = hash(&body, record, &parents)?;
        let (origin, nonce, timestamp, author, stored) = match body {
            StoredBody::Creation { root, nonce, timestamp, author, operations } => {
                (Origin::Creation { root }, nonce, timestamp, author, operations)
            }
            StoredBody::Update { nonce, timestamp, author, operations } => {
                (Origin::Update, nonce, timestamp, author, operations)
            }
        };
        let operations = stored.into_iter().map(Operation::try_from).collect::<Result<_, _>>()?;
        let attested = attested(&row.attestations)?;
        let names_author = author != StoredAuthor::Unknown;
        Ok(Event { id, hash, record, nonce, timestamp, origin, parents, operations, names_author, attested })
    }

    fn clock(text: &str) -> Result<Clock, DecodeError> {
        let named: Vec<(u32, String)> = serde_json::from_str(text).map_err(|_| DecodeError::Shape)?;
        if serde_json::to_string(&named).map_err(|_| DecodeError::Shape)? != text {
            return Err(DecodeError::NotAsWritten);
        }
        let entry = |(generation, id): &(u32, String)| Some((*generation, Id::from_text(id)?));
        let clock: Clock = named.iter().map(entry).collect::<Option<_>>().ok_or(DecodeError::Id)?;
        // A clock is written in the order of the events' ids, each once, and generations begin at 1.
        if !clock.is_sorted_by(|a, b| a.1 < b.1) || clock.iter().any(|(generation, _)| *generation == 0) {
            return Err(DecodeError::NotAsWritten);
        }
        Ok(clock)
    }

    fn values(buffer: &[u8]) -> Result<Values, DecodeError> {
        let stored = decode::<BTreeMap<StoredProperty, StoredWritten>>(state_values(buffer)?)?;
        let written = |(property, (value, (generation, event))): (StoredProperty, StoredWritten)| {
            let value = value.map(Value::try_from).transpose()?;
            Ok((property.set()?, Written { value, generation, event }))
        };
        stored.into_iter().map(written).collect()
    }

    fn texts(buffer: &[u8]) -> Result<BTreeMap<Id, String>, DecodeError> {
        Ok(Texts::of_state(buffer)?.read()?)
    }

    fn component(key: &[u8]) -> Result<Component, DecodeError> {
        Ok(decode::<StoredComponent>(key)?.into())
    }
}

fn hash(body: &StoredBody, record: Id, parents: &Clock) -> Result<Id, DecodeError> {
    let mut hasher = Sha256::new();
    match body {
        StoredBody::Creation { root, nonce, timestamp, author, operations } => {
            hasher.update(CREATION_TAG);
            hasher.update(encode(&(root, nonce, timestamp, author, operations))?);
        }
        StoredBody::Update { nonce, timestamp, author, operations } => {
            hasher.update(UPDATE_TAG);
            hasher.update(encode(&(record, author, nonce, timestamp, operations, parents))?);
        }
    }
    Ok(Id(hasher.finalize().into()))
}

impl TryFrom<StoredOperation> for Operation {
    type Error = DecodeError;

    fn try_from(stored: StoredOperation) -> Result<Self, DecodeError> {
        match stored {
            StoredOperation::Membership(StoredMembership::Add(component)) => {
                Ok(Operation::Membership(component.into()))
            }
            StoredOperation::Batch { backend, changes } => match backend.as_str() {
                LAST_WRITER_WINS => {
                    Ok(Operation::Changes(changes.iter().map(|c| entries(c)).collect::<Result<_, _>>()?))
                }
                TEXT => Ok(Operation::Edits(changes.into_iter().map(TextChange::read).collect::<Result<_, _>>()?)),
                _ => Err(DecodeError::Backend),
            },
        }
    }
}

fn entries(change: &[u8]) -> Result<Entries, DecodeError> {
    let stored = decode::<BTreeMap<StoredProperty, Option<StoredValue>>>(&change_entries(change)?)?;
    let entry = |(property, value): (StoredProperty, Option<StoredValue>)| {
        Ok((property.set()?, value.map(Value::try_from).transpose()?))
    };
    stored.into_iter().map(entry).collect()
}

impl From<StoredComponent> for Component {
    fn from(stored: StoredComponent) -> Self {
        match stored {
            StoredComponent::Defined(id) => Component::Defined(id),
            StoredComponent::BuiltIn(built_in) => Component::BuiltIn(match built_in {
                StoredBuiltInComponent::System => BuiltInComponent::System,
                StoredBuiltInComponent::Component => BuiltInComponent::Component,
                StoredBuiltInComponent::Property => BuiltInComponent::Property,
                StoredBuiltInComponent::Declaration => BuiltInComponent::Declaration,
            }),
        }
    }
}

impl StoredProperty {
    /// The property as one that a value is set under, which the record's own id is not.
    fn set(self) -> Result<Property, DecodeError> {
        let built_in = match self {
            StoredProperty::RecordId => return Err(DecodeError::IdSet),
            StoredProperty::Defined(id) => return Ok(Property::Defined(id)),
            StoredProperty::BuiltIn(built_in) => built_in,
        };
        Ok(Property::BuiltIn(match built_in {
            StoredBuiltInProperty::Item => BuiltInProperty::Item,
            StoredBuiltInProperty::Label => BuiltInProperty::Label,
            StoredBuiltInProperty::Name => BuiltInProperty::Name,
            StoredBuiltInProperty::MintedFor => BuiltInProperty::MintedFor,
            StoredBuiltInProperty::Backend => BuiltInProperty::Backend,
            StoredBuiltInProperty::ValueType => BuiltInProperty::ValueType,
            StoredBuiltInProperty::TargetModel => BuiltInProperty::TargetModel,
            StoredBuiltInProperty::Model => BuiltInProperty::Model,
            StoredBuiltInProperty::Property => BuiltInProperty::Property,
            StoredBuiltInProperty::Optional => BuiltInProperty::Optional,
        }))
    }
}

impl TryFrom<StoredValue> for Value {
    type Error = DecodeError;

    fn try_from(stored: StoredValue) -> Result<Self, DecodeError> {
        Ok(match stored {
            StoredValue::I16(number) => Value::I16(number),
            StoredValue::I32(number) => Value::I32(number),
            StoredValue::I64(number) => Value::I64(number),
            StoredValue::F64(number) => Value::F64(number.to_bits()),
            StoredValue::Bool(truth) => Value::Bool(truth),
            StoredValue::Text(text) => Value::Text(text),
            StoredValue::Reference(id) => Value::Reference(id),
            StoredValue::Object(bytes) => Value::Object(bytes),
            StoredValue::Binary(bytes) => Value::Binary(bytes),
            StoredValue::Json(text) => {
                let parsed: serde_json::Value = serde_json::from_slice(&text).map_err(|_| DecodeError::Shape)?;
                // A key given twice would be lost here without a word.
                if serde_json::to_vec(&parsed).map_err(|_| DecodeError::Shape)? != text {
                    return Err(DecodeError::NotAsWritten);
                }
                Value::Json(parsed)
            }
        })
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod writing;
