//! What a translation meets that is carried and that whoever carries the store should know of.

use std::collections::BTreeMap;

use crate::carry::c8df01cc::shapes::{Id32, PropertyId};

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Met {
    /// What the strings inside JSON values name, by property.
    pub ids_in_values: BTreeMap<PropertyId, IdsInValues>,
    /// Strings that are, whole, the id of a carried record, by property. Each is carried as it is.
    pub ids_as_strings: BTreeMap<PropertyId, usize>,
    /// Strings that should be JSON and are not, by property. Each is carried as it is.
    pub no_json: BTreeMap<PropertyId, usize>,
    pub absent_references: Vec<AbsentReference>,
    /// Entries that clear a value which a component comes with, or what says more of it, before there was
    /// one, by property. Each is left out.
    pub cleared_before_a_value: BTreeMap<PropertyId, usize>,
    pub missing_values: Vec<MissingValue>,
    pub events_with_several_parents: usize,
    pub events_with_several_batches_of_a_backend: usize,
    pub batches_of_several_changes: usize,
    /// Writes of one property at one generation, each of which a later write followed: each set of them
    /// counts once.
    pub settled_ties: usize,
    pub ties: Vec<Tie>,
}

/// Writes of one property of a record that nothing settled: none of their events follows another, and no later
/// write of the property follows one of them. The value that the old store has is carried as the one that stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tie {
    pub record: Id32,
    pub property: PropertyId,
    /// The events, each with its generation, in the order of these.
    pub between: Vec<(u32, Id32)>,
    /// The one whose value the old store has, by the record's own state there.
    pub stands: Id32,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct IdsInValues {
    /// Those that name a carried record. Each is written as that record's new id.
    pub of_records: usize,
    /// Those that name an event. Each is carried as it is.
    pub of_events: usize,
    /// Those that have an id's shape and name nothing in the store. Each is carried as it is.
    pub of_nothing: usize,
}

/// That a record has no value for a property where another says that it should. It is carried without.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MissingValue {
    pub record: Id32,
    pub property: PropertyId,
}

/// A reference to a record that the store does not hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AbsentReference {
    pub record: Id32,
    pub event: Id32,
    pub property: PropertyId,
    pub to: Id32,
}
