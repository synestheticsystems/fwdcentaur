//! What of fwd's own components stands in the Commons' general ones now: eight properties, and with
//! them the components that a record of fwd's comes to be in.

use super::general::{GeneralComponent, GENERAL};
use super::{Table, INTENTION};
use crate::store::{Id, Property, Store};

/// Each property of fwd's own that moved, by the label of its component and its name, with the end of the
/// label of the general component that has it now.
const MOVED: [(&str, &str, &str); 8] = [
    ("task", "title", "title"),
    ("scope", "title", "title"),
    ("decision", "title", "title"),
    ("task", "what", "description"),
    ("task", "why", "reason"),
    ("task", "done_when", "acceptance_criteria"),
    ("task", "priority", "priority"),
    ("task", "labels", "labels"),
];

/// The general components that a record comes to be in with one of its own, in the order they are added.
const BROUGHT: [(&str, &[&str]); 3] = [
    ("task", &["title", "description", "reason", "acceptance_criteria", "priority", "labels"]),
    ("scope", &["title"]),
    ("decision", &["title"]),
];
const BROUGHT_BY_AN_INTENTION: [&str; 2] = ["title", "description"];

/// A property of the old store whose values stand under one of the general components' now.
pub struct MovedProperty {
    pub old: Id,
    pub new: Id,
}

/// The moved properties that the old catalog defines. Such a definition's id is another in every store,
/// so each is found by its label and its name among those made in a node.
pub fn moved_properties(old: &Store) -> Vec<MovedProperty> {
    let found = MOVED.iter().filter_map(|(label, name, general)| {
        let property = old.catalog.property_of(own_component(old, label)?, name)?;
        Some(MovedProperty { old: property, new: general_component(general).property })
    });
    found.collect()
}

/// The old components that bring others, each with those it brings.
pub(super) fn components_brought(old: &Store, table: &Table) -> Vec<(Id, Vec<Id>)> {
    let ids = |generals: &[&str]| generals.iter().map(|general| general_component(general).component).collect();
    let own = BROUGHT.iter().filter_map(|(label, generals)| Some((own_component(old, label)?, ids(generals))));
    let intention = table.component(INTENTION).map(|line| (line.old_id, ids(&BROUGHT_BY_AN_INTENTION)));
    own.chain(intention).collect()
}

/// The component of fwd's own with this label. The Commons can have one of the same.
pub fn own_component(store: &Store, label: &str) -> Option<Id> {
    store.catalog.labelled(label).find(|id| store.made_in_a_node(*id))
}

/// The property of this name that was made for fwd's own component with this label.
pub fn own_property(store: &Store, label: &str, name: &str) -> Option<Property> {
    store.catalog.property_of(own_component(store, label)?, name).map(Property::Defined)
}

/// The general component whose label ends in `name`.
pub(super) fn general_component(name: &str) -> &'static GeneralComponent {
    let found = GENERAL.iter().find(|component| component.label.rsplit('.').next() == Some(name));
    found.expect("every general component named here is one of the six")
}
