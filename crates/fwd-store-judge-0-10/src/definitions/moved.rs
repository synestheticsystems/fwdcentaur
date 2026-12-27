//! What of fwd's own components stands elsewhere now: eighteen properties, and with them the components that
//! a record of fwd's comes to be in.

use std::collections::BTreeMap;

use super::general::{GeneralComponent, GENERAL};
use super::{DefinitionTable, Label, COMMONS, INTENTION};
use crate::store::{Id, Property, Store};
use Label::{Commons, Own};

/// A property of fwd's own that moved: its component and its name, and where its values stand now.
struct Moved {
    label: &'static str,
    name: &'static str,
    label_now: Label,
    name_now: &'static str,
}

const fn moved(label: &'static str, name: &'static str, label_now: Label, name_now: &'static str) -> Moved {
    Moved { label, name, label_now, name_now }
}

const MOVED: [Moved; 18] = [
    moved("task", "title", Commons("records.title"), "title"),
    moved("scope", "title", Commons("records.title"), "title"),
    moved("decision", "title", Commons("records.title"), "title"),
    moved("task", "what", Commons("records.description"), "description"),
    moved("task", "why", Commons("records.reason"), "reason"),
    moved("task", "done_when", Commons("records.acceptance_criteria"), "criteria"),
    moved("task", "priority", Commons("records.priority"), "priority"),
    moved("task", "labels", Commons("records.labels"), "labels"),
    moved("message", "project", Own("placement"), "project"),
    moved("message", "author", Commons("records.created"), "by"),
    moved("message", "created", Commons("records.created"), "created"),
    moved("message", "content", Commons("messaging.message"), "content"),
    moved("message", "reply_to", Commons("messaging.message"), "reply_to"),
    moved("message", "thread", Commons("messaging.message"), "thread"),
    moved("message", "edited", Commons("records.edited"), "edited"),
    moved("message", "edited_by", Commons("records.edited"), "by"),
    moved("message", "resolved", Commons("records.closed"), "closed"),
    moved("message", "resolved_by", Commons("records.closed"), "by"),
];

/// The components that a record comes to be in with one of fwd's own.
const BROUGHT: [(&str, &[Label]); 4] = [
    (
        "task",
        &[
            Commons("records.title"),
            Commons("records.description"),
            Commons("records.reason"),
            Commons("records.acceptance_criteria"),
            Commons("records.priority"),
            Commons("records.labels"),
        ],
    ),
    ("scope", &[Commons("records.title")]),
    ("decision", &[Commons("records.title")]),
    ("message", &[Own("placement"), Commons("messaging.message"), Commons("records.created")]),
];
const BROUGHT_BY_AN_INTENTION: [Label; 2] = [Commons("records.title"), Commons("records.description")];

/// The moved properties that the old catalog defines. Such a definition's id is another in every store, so
/// each is found by its label and its name among those made in a node.
pub fn moved_properties(old: &Store) -> impl Iterator<Item = Id> + '_ {
    MOVED.iter().filter_map(|moved| property_made_for(old, moved.label, moved.name))
}

/// Where definitions stand now that no partner says: `None` for one that the new store has nowhere, since the
/// old one never defined what of fwd's own takes its place.
pub(super) struct MovedPlaces<'a> {
    pub old: &'a Store,
    pub table: &'a DefinitionTable,
    pub partners: &'a BTreeMap<Id, Id>,
}

impl MovedPlaces<'_> {
    /// Each moved property of the old catalog, with the one that has its values now.
    pub fn properties(&self) -> BTreeMap<Id, Option<Id>> {
        let placed = MOVED.iter().filter_map(|moved| {
            let now = match moved.label_now {
                Commons(label) => commons_property(self.table, label, moved.name_now),
                Own(label) => property_made_for(self.old, label, moved.name_now).and_then(|id| self.partner(id)),
            };
            Some((property_made_for(self.old, moved.label, moved.name)?, now))
        });
        placed.collect()
    }

    /// The old components that bring others, each with those it brings.
    pub fn components_brought(&self) -> BTreeMap<Id, Vec<Option<Id>>> {
        let ids = |labels: &[Label]| labels.iter().map(|label| self.component(*label)).collect();
        let own = BROUGHT.iter().filter_map(|(label, brought)| Some((own_component(self.old, label)?, ids(brought))));
        let intention = self.table.component(INTENTION).map(|line| (line.old_id, ids(&BROUGHT_BY_AN_INTENTION)));
        own.chain(intention).collect()
    }

    fn component(&self, label: Label) -> Option<Id> {
        match label {
            Commons(label) => commons_component(self.table, label),
            Own(label) => own_component(self.old, label).and_then(|id| self.partner(id)),
        }
    }

    fn partner(&self, old: Id) -> Option<Id> {
        self.partners.get(&old).copied()
    }
}

/// The component of fwd's own with this label. The Commons can have one of the same.
pub fn own_component(store: &Store, label: &str) -> Option<Id> {
    store.catalog.labelled(label).find(|id| store.made_in_a_node(*id))
}

/// The property of this name that was made for fwd's own component with this label.
pub fn own_property(store: &Store, label: &str, name: &str) -> Option<Property> {
    property_made_for(store, label, name).map(Property::Defined)
}

fn property_made_for(store: &Store, label: &str, name: &str) -> Option<Id> {
    store.catalog.property_of(own_component(store, label)?, name)
}

/// The present id of the Commons' component with this label, which `COMMONS` stands before now.
pub fn commons_component(table: &DefinitionTable, label: &str) -> Option<Id> {
    general_component(label).map(|general| general.component).or_else(|| table.component(label)?.new_id)
}

/// The present id of a property of the Commons, by the label of its component and its name.
pub fn commons_property(table: &DefinitionTable, label: &str, name: &str) -> Option<Id> {
    match general_component(label) {
        Some(general) => (general.name == name).then_some(general.property),
        None => table.property(label, name)?.new_id,
    }
}

/// The general component with this label.
pub(super) fn general_component(label: &str) -> Option<&'static GeneralComponent> {
    GENERAL.iter().find(|general| general.label.strip_prefix(COMMONS) == Some(label))
}
