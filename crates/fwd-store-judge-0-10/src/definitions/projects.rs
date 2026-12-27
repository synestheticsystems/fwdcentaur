//! Which project a record is of: what the record holds under the property `project` of a component of fwd's
//! own that it is in.

use std::collections::{BTreeMap, BTreeSet};

use super::COMMONS;
use crate::store::{Component, Id, Property, Record, Store, Value};

pub struct Projects {
    /// The property by which each component of fwd's own names a project, for those that have one.
    named_by: BTreeMap<Component, Property>,
}

impl Projects {
    pub fn of_the_old(store: &Store) -> Self {
        Self::of(store, |component| store.made_in_a_node(component))
    }

    /// No definition of the new store says what it was made in, but each of the Commons' does so by its label.
    pub fn of_the_new(store: &Store) -> Self {
        Self::of(store, |component| store.catalog.label(component).is_some_and(|label| !label.starts_with(COMMONS)))
    }

    fn of(store: &Store, is_fwd_s: impl Fn(Id) -> bool) -> Self {
        let own = store.catalog.components.keys().filter(|component| is_fwd_s(**component));
        let named_by = own.filter_map(|component| {
            let property = store.catalog.property_of(*component, "project")?;
            Some((Component::Defined(*component), Property::Defined(property)))
        });
        Self { named_by: named_by.collect() }
    }

    /// Every project that the record names at present. A right record names one.
    pub fn of_record(&self, record: &Record) -> BTreeSet<Id> {
        let properties = record.components.iter().filter_map(|component| self.named_by.get(component));
        properties.filter_map(|property| record.value(*property).and_then(Value::as_reference)).collect()
    }

    /// The project that the record names, where it names one and no other.
    pub fn one_of_record(&self, record: &Record) -> Option<Id> {
        let mut named = self.of_record(record).into_iter();
        named.next().filter(|_| named.next().is_none())
    }
}
