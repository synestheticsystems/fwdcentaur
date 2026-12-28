//! What an event sets and a state holds, in one shape for both stored formats: components,
//! properties and values. Each format's reader makes these from its own encoding, and everything the
//! judge compares, it compares in this shape.

use std::collections::BTreeMap;

use super::id::Id;

/// What a record can be in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Component {
    BuiltIn(BuiltInComponent),
    /// One the catalog defines, by its definition's id.
    Defined(Id),
}

/// The components no catalog defines, since the catalog is made of their records.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum BuiltInComponent {
    /// The system root's own; the new format has none.
    System,
    Component,
    Property,
    Declaration,
}

/// What a last-writer-wins value stands under.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Property {
    BuiltIn(BuiltInProperty),
    /// One the catalog defines, by its definition's id.
    Defined(Id),
}

/// The properties of the built-in components.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum BuiltInProperty {
    /// The system root's own; the new format has none.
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

impl BuiltInProperty {
    /// The name both Ankurahs write it by.
    pub fn name(self) -> &'static str {
        match self {
            Self::Item => "item",
            Self::Label => "label",
            Self::Name => "name",
            Self::MintedFor => "minted_for",
            Self::Backend => "backend",
            Self::ValueType => "value_type",
            Self::TargetModel => "target_model",
            Self::Model => "model",
            Self::Property => "property",
            Self::Optional => "optional",
        }
    }
}

/// A last-writer-wins value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    I16(i16),
    I32(i32),
    I64(i64),
    /// By its bits, so that two values are equal only where nothing differs.
    F64(u64),
    Bool(bool),
    Text(String),
    Reference(Id),
    Object(Vec<u8>),
    Binary(Vec<u8>),
    /// Parsed: two texts of one JSON value are one value.
    Json(serde_json::Value),
}

impl Value {
    /// The word a property's definition declares a value of this kind by.
    pub fn declared_type(&self) -> &'static str {
        match self {
            Self::I16(_) => "i16",
            Self::I32(_) => "i32",
            Self::I64(_) => "i64",
            Self::F64(_) => "f64",
            Self::Bool(_) => "bool",
            Self::Text(_) => "string",
            Self::Reference(_) => "entityid",
            Self::Object(_) => "object",
            Self::Binary(_) => "binary",
            Self::Json(_) => "json",
        }
    }

    pub fn as_text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }

    pub fn as_reference(&self) -> Option<Id> {
        match self {
            Self::Reference(id) => Some(*id),
            _ => None,
        }
    }
}

/// One last-writer-wins change: what it sets, and with `None` what it clears.
pub type Entries = BTreeMap<Property, Option<Value>>;

/// A present last-writer-wins value and the event that wrote it. A cleared one stands with no value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Written {
    pub value: Option<Value>,
    pub generation: u32,
    pub event: Id,
}

/// The present last-writer-wins values of a record.
pub type Values = BTreeMap<Property, Written>;
