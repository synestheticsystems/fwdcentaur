//! What an id of the old store has become in the new one: a record's by the pairing, and a definition's
//! by the table, by the moves of fwd's own properties, or by the pairing like any record's.

use std::collections::BTreeMap;

use super::{moved_properties, Table};
use crate::store::{Component, Id, Property, Store};

pub struct Translation<'a> {
    table: &'a Table,
    /// Each old record that has a partner, with it.
    partners: &'a BTreeMap<Id, Id>,
    moved: BTreeMap<Id, Id>,
    brought: BTreeMap<Id, Vec<Id>>,
}

impl<'a> Translation<'a> {
    pub fn new(old: &Store, table: &'a Table, partners: &'a BTreeMap<Id, Id>) -> Self {
        let moved = moved_properties(old).into_iter().map(|property| (property.old, property.new)).collect();
        let brought = super::moved::components_brought(old, table).into_iter().collect();
        Self { table, partners, moved, brought }
    }

    /// The partner of a record, which a minted definition does not have.
    pub fn record(&self, old: Id) -> Option<Id> {
        self.partners.get(&old).copied()
    }

    /// What a definition is now, by which the catalog's own references and every key are carried.
    pub fn definition(&self, old: Id) -> Option<Id> {
        match self.table.line_of(old) {
            Some(line) => line.new_id,
            None => self.record(old),
        }
    }

    pub fn component(&self, old: Component) -> Option<Component> {
        match old {
            Component::BuiltIn(_) => Some(old),
            Component::Defined(id) => self.definition(id).map(Component::Defined),
        }
    }

    /// The components that a record comes to be in with `old`, beside what `old` itself has become.
    pub fn brought_by(&self, old: Component) -> impl Iterator<Item = Component> + '_ {
        let brought = match old {
            Component::Defined(id) => self.brought.get(&id),
            Component::BuiltIn(_) => None,
        };
        brought.into_iter().flatten().map(|id| Component::Defined(*id))
    }

    pub fn property(&self, old: Property) -> Option<Property> {
        match old {
            Property::BuiltIn(_) => Some(old),
            Property::Defined(id) => self.text_key(id).map(Property::Defined),
        }
    }

    pub fn text_key(&self, old: Id) -> Option<Id> {
        self.moved.get(&old).copied().or_else(|| self.definition(old))
    }
}
