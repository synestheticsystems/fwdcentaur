//! Why a store is not translated.

use std::error::Error;
use std::fmt;
use std::mem::discriminant;

use crate::carry::by_sort::write_by_sort;
use crate::carry::c8df01cc::shapes::{Id32, PropertyId, ShapeError};
use crate::carry::change::{TextError, WriteError};

/// Something that no rule says how to carry. Most of these Ankurah 0.10.2 could hold: what is refused is
/// to guess.
#[derive(Debug, thiserror::Error)]
pub enum CannotCarry {
    // Of what an event is, and of its place among the others.
    #[error("it is attested, and an attestation signs bytes that change")]
    Attested,
    #[error("its author is the system root, which Ankurah 0.10 does not have")]
    AuthorIsRoot,
    #[error("its author is {0}, and no rule says what a named author becomes")]
    AuthorIsNamed(Id32),
    #[error("its parent {0} is not carried")]
    ParentNotCarried(Id32),
    #[error("it adds the record to no component, which a creation event must")]
    CreationWithoutComponent,
    #[error("nothing is left of it")]
    NothingLeft,

    // Of the ids it names.
    #[error("{role} {id}, which is not carried ({why})")]
    NotCarried { role: Role, id: Id32, why: &'static str },
    #[error("{role} {id}, which is refused itself")]
    NamesRefused { role: Role, id: Id32 },
    #[error("{role} {id}, which the store does not hold and the plan does not name as absent")]
    NotInStore { role: Role, id: Id32 },
    #[error("{role} {id}, which is no definition of one")]
    NotDefined { role: Role, id: Id32 },
    #[error("it adds the record to the system component, which Ankurah 0.10 does not have")]
    SystemComponent,
    #[error("it adds the record to a component that the record is in already once it is carried, by {0}")]
    ComponentTwice(String),
    #[error("it writes under `item`, which Ankurah 0.10 does not have")]
    ItemProperty,
    #[error("it writes under `id`, which no value can have")]
    IdProperty,
    #[error("it writes {second} where the record has {first}, and both become the property {new}")]
    TwoPropertiesBecomeOne { first: PropertyId, second: PropertyId, new: ankurah::PropertyId },

    // Of its changes and their values.
    #[error("it has a change of the backend {0:?}, for which there is no translation")]
    Backend(String),
    #[error("it writes {property} in a change of the backend {backend:?}, which is not the one its definition gives")]
    BackendNotDeclared { property: PropertyId, backend: &'static str },
    #[error("it writes a value of another kind under {property} than its definition gives, {declared:?}")]
    KindNotDeclared { property: PropertyId, declared: String },
    #[error("it has a last-writer-wins change of nothing, which Ankurah writes none of")]
    EmptyChange,
    #[error("a change: {0}")]
    Shape(#[from] ShapeError),
    #[error("a change is not written anew: {0}")]
    Write(#[from] WriteError),
    #[error(transparent)]
    Text(#[from] TextError),
    #[error("the JSON it writes under {property} does not parse: {error}")]
    Json { property: PropertyId, error: serde_json::Error },
    #[error("the JSON it writes under {property} is of other bytes once it is written again")]
    JsonNotAsWritten { property: PropertyId },
    #[error("the JSON it writes under {property} has the id of a record, {id}, for the key of an object")]
    IdIsKey { property: PropertyId, id: Id32 },
    #[error("the value it writes under {property} is not worked out anew: {error}")]
    NotWorkedOut { property: PropertyId, error: Box<dyn Error + Send + Sync> },

    // Of a string that becomes a text.
    #[error("it sets {0}, which is to become a text and is no string")]
    NoStringForText(PropertyId),
    #[error("it sets a string that becomes a text beside a change of a text")]
    StringBesideText,
    #[error("it sets a string that becomes a text more than once")]
    StringSetTwice,
    #[error("it sets a string that becomes a text and does not follow {0}, which sets one too")]
    StringsOnTwoBranches(Id32),
    #[error("the text it writes under {0} does not read as the string it stands for")]
    TextIsNotTheString(PropertyId),

    // Of a component that comes with a value.
    #[error("it writes {property} and neither follows {first}, which first gives the value that a component comes with, nor comes before it")]
    BesideTheFirstValue { property: PropertyId, first: Id32 },
    #[error("it sets {property}, which says more of a value of {value}, and there is none yet")]
    NoValueToSayMoreOf { property: PropertyId, value: PropertyId },
    #[error("it clears {property}, which cannot be none once it was given")]
    ValueCleared { property: PropertyId },
    #[error("it has a value for {property}, and {other} is not what it must be beside one")]
    ValueWithoutItsCondition { property: PropertyId, other: PropertyId },

    // Of a record as a whole.
    #[error("its state is attested, and an attestation signs bytes that change")]
    StateAttested,
    #[error("its state holds a buffer of the backend {0:?}, for which there is no translation")]
    StateBackend(String),
    #[error("the value it has for {property} is that of event {stands}, which stands over event {over} by its id alone, and by the new ids the other would stand")]
    ValueTurns { property: PropertyId, stands: Id32, over: Id32 },
}

/// How something names a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Component,
    Property,
    Reference,
    InValue,
}

impl fmt::Display for Role {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Component => "it adds the record to the component",
            Self::Property => "it writes under the property",
            Self::Reference => "it holds a reference to",
            Self::InValue => "it holds in a value the id",
        })
    }
}

/// A refusal with what it is of: an event of a record, or the record as a whole.
#[derive(Debug)]
pub struct Refused {
    pub record: Id32,
    pub event: Option<Id32>,
    pub refusal: CannotCarry,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.event {
            Some(event) => write!(f, "event {event} of record {}: {}", self.record, self.refusal),
            None => write!(f, "record {}: {}", self.record, self.refusal),
        }
    }
}

/// Everything in a store that is refused. An event that names a refused one is refused for that, unless
/// it is for something of its own.
#[derive(Debug, Default)]
pub struct AllRefused(pub Vec<Refused>);

impl fmt::Display for AllRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_by_sort(f, &self.0, |a, b| discriminant(&a.refusal) == discriminant(&b.refusal))
    }
}
