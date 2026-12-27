//! What must be known of one application's store to carry it, given as data. Everything is named by its
//! old id, since a store can hold two definitions under one label.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::error::Error;
use std::fmt;

use ankurah::{EntityId, Value};

use crate::carry::c8df01cc::shapes::{self as old, Id32};

/// A plan that says nothing carries every record, and each definition as the record it is.
#[derive(Debug, Default)]
pub struct Plan {
    /// The records that are not carried, each with why.
    pub not_carried: HashMap<Id32, &'static str>,
    /// The definitions in whose place the new store holds another, by the id of that one. The old one is
    /// among those that are not carried.
    pub mapped: HashMap<Id32, EntityId>,
    /// The properties whose values go to another property than the one that takes the old one's place.
    pub moved: HashMap<Id32, Moved>,
    /// The components that an event adds beside another one, directly after it and in this order.
    pub brings: HashMap<Id32, Vec<NewDefinition>>,
    /// The components that a record comes into with the first value of a property. Where one event adds
    /// several, in this order.
    pub comes_with: Vec<ComesWith>,
    /// The properties whose values hold ids though their kind does not say so. A JSON value needs no
    /// entry: every one is searched for ids.
    pub holds_ids: HashMap<Id32, HoldsIds>,
    /// The ids that references name and that are no record of the store. A reference to one is carried
    /// as it is; one to an id that is neither a record nor here is refused.
    pub absent: HashSet<Id32>,
}

/// A component or a property of the new store that takes in what was under another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewDefinition {
    /// The one of this id, which it has in every store.
    Of(EntityId),
    /// The one in the place of the old definition of this id: one that a node made has another id in each
    /// store, and its new one is known only once it is translated.
    InPlaceOf(Id32),
}

impl NewDefinition {
    /// The old definition whose place it is in, if it is given so.
    pub fn old(&self) -> Option<Id32> {
        match self {
            Self::Of(_) => None,
            Self::InPlaceOf(old) => Some(*old),
        }
    }
}

/// Where the values of a property go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moved {
    /// To this property, as they are.
    To(NewDefinition),
    /// Last-writer-wins strings to this property, which is a collaborative text.
    ToText(NewDefinition),
}

impl Moved {
    pub fn to(&self) -> &NewDefinition {
        match self {
            Self::To(to) | Self::ToText(to) => to,
        }
    }
}

/// A component whose being there says that a value was given, so that a record that never had one is not in
/// it. Where the values go is said by [`Plan::moved`], as for any other.
#[derive(Debug, Clone, PartialEq)]
pub struct ComesWith {
    pub component: NewDefinition,
    /// The property whose first value adds the component, last of all that the event does.
    pub value: Id32,
    /// Those that say more of that value, and that have none before it.
    pub beside: Vec<Id32>,
    /// Written wherever the value is given, and cleared wherever it is cleared.
    pub constant: Option<Constant>,
    /// Whether the value can be none again once it was given.
    pub can_be_cleared: bool,
    /// Another property, and what it is on every record that now has the value.
    pub only_where: Option<(Id32, old::Value)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Constant {
    pub property: NewDefinition,
    pub value: Value,
}

/// How a property's strings hold ids.
pub enum HoldsIds {
    /// They are JSON as text.
    JsonAsText,
    /// They are worked out of other values of the record, ids among them, and are to be worked out anew.
    WorkedOut(Box<WorkOut>),
}

impl fmt::Debug for HoldsIds {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::JsonAsText => "JsonAsText",
            Self::WorkedOut(_) => "WorkedOut",
        })
    }
}

/// Gives the new value of a property from what the record holds after the event that set the old one, or
/// says why the old one is not what it should be.
pub type WorkOut = dyn Fn(&ValuesAfter) -> Result<Value, Box<dyn Error + Send + Sync>>;

/// The last-writer-wins values of a record after one of its events, each by its old property.
#[derive(Debug)]
pub struct ValuesAfter {
    pub old: BTreeMap<old::PropertyId, old::Value>,
    /// What they become. Those that are to be worked out are not among them.
    pub new: BTreeMap<old::PropertyId, Value>,
}
