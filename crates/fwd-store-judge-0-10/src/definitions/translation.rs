//! What an id of the old store has become in the new one: a record's by the pairing, and a definition's
//! by the table, by the moves of fwd's own properties, or by the pairing like any record's.

use std::collections::BTreeMap;

use super::moved::MovedPlaces;
use super::DefinitionTable;
use crate::store::{Component, Id, Property, Store};

pub struct Translation<'a> {
    table: &'a DefinitionTable,
    /// Each old record that has a partner, with it.
    partners: &'a BTreeMap<Id, Id>,
    /// Each property that stands elsewhere now, with the one that has its values.
    moved: BTreeMap<Id, Option<Id>>,
    brought: BTreeMap<Id, Vec<Option<Id>>>,
}

impl<'a> Translation<'a> {
    pub fn new(old: &Store, table: &'a DefinitionTable, partners: &'a BTreeMap<Id, Id>) -> Self {
        let places = MovedPlaces { old, table, partners };
        Self { table, partners, moved: places.properties(), brought: places.components_brought() }
    }

    /// Each old record that has a partner, with it.
    pub fn partners(&self) -> &'a BTreeMap<Id, Id> {
        self.partners
    }

    /// The partner of a record, which a minted definition does not have.
    pub fn record(&self, old: Id) -> Option<Id> {
        self.partners.get(&old).copied()
    }

    /// What a definition is now, by which the catalog's own references and every key are carried.
    pub fn definition(&self, old: Id) -> Option<Id> {
        match (self.moved.get(&old), self.table.line_of(old)) {
            (Some(now), _) => *now,
            (None, Some(line)) => line.new_id,
            (None, None) => self.record(old),
        }
    }

    pub fn component(&self, old: Component) -> Option<Component> {
        match old {
            Component::BuiltIn(_) => Some(old),
            Component::Defined(id) => self.definition(id).map(Component::Defined),
        }
    }

    /// The components that a record comes to be in with `old`, beside what `old` itself has become; `None` for
    /// one that the new store has nowhere.
    pub fn brought_by(&self, old: Component) -> impl Iterator<Item = Option<Component>> + '_ {
        let brought = match old {
            Component::Defined(id) => self.brought.get(&id),
            Component::BuiltIn(_) => None,
        };
        brought.into_iter().flatten().map(|id| id.map(Component::Defined))
    }

    pub fn property(&self, old: Property) -> Option<Property> {
        match old {
            Property::BuiltIn(_) => Some(old),
            Property::Defined(id) => self.definition(id).map(Property::Defined),
        }
    }
}
