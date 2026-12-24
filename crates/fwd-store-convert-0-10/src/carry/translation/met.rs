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
    pub events_with_several_parents: usize,
    pub events_with_several_batches_of_a_backend: usize,
    pub batches_of_several_changes: usize,
    /// Writes of one property at one generation, of which a later write left none standing: each set of
    /// them counts once.
    pub settled_ties: usize,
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

/// A reference to a record that the store does not hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AbsentReference {
    pub record: Id32,
    pub event: Id32,
    pub property: PropertyId,
    pub to: Id32,
}
