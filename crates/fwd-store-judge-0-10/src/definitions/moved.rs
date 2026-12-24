//! What of fwd's own components stands elsewhere now: eighteen properties, and with them the components that
//! a record of fwd's comes to be in.

use std::collections::BTreeMap;

use super::general::{GeneralComponent, GENERAL};
use super::{Label, Table, COMMONS, INTENTION};
use crate::store::{Id, Property, Store};
use Label::{Commons, Own};

/// Each property of fwd's own that moved, by its component and its name, with where its values stand now.
const MOVED: [((&str, &str), (Label, &str)); 18] = [
    (("task", "title"), (Commons("records.title"), "title")),
    (("scope", "title"), (Commons("records.title"), "title")),
    (("decision", "title"), (Commons("records.title"), "title")),
    (("task", "what"), (Commons("records.description"), "description")),
    (("task", "why"), (Commons("records.reason"), "reason")),
    (("task", "done_when"), (Commons("records.acceptance_criteria"), "criteria")),
    (("task", "priority"), (Commons("records.priority"), "priority")),
    (("task", "labels"), (Commons("records.labels"), "labels")),
    (("message", "project"), (Own("placement"), "project")),
    (("message", "author"), (Commons("records.created"), "by")),
    (("message", "created"), (Commons("records.created"), "created")),
    (("message", "content"), (Commons("messaging.message"), "content")),
    (("message", "reply_to"), (Commons("messaging.message"), "reply_to")),
    (("message", "thread"), (Commons("messaging.message"), "thread")),
    (("message", "edited"), (Commons("records.edited"), "edited")),
    (("message", "edited_by"), (Commons("records.edited"), "by")),
    (("message", "resolved"), (Commons("records.closed"), "closed")),
    (("message", "resolved_by"), (Commons("records.closed"), "by")),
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
    MOVED.iter().filter_map(|((label, name), _)| property_made_for(old, label, name))
}

/// Where definitions stand now that no partner says: `None` for one that the new store has nowhere, since the
/// old one never defined what of fwd's own takes its place.
pub(super) struct Places<'a> {
    pub old: &'a Store,
    pub table: &'a Table,
    pub partners: &'a BTreeMap<Id, Id>,
}

impl Places<'_> {
    /// Each moved property of the old catalog, with the one that has its values now.
    pub fn properties(&self) -> BTreeMap<Id, Option<Id>> {
        let placed = MOVED.iter().filter_map(|((label, name), (home, name_now))| {
            let now = match home {
                Commons(home) => commons_property(self.table, home, name_now),
                Own(home) => property_made_for(self.old, home, name_now).and_then(|id| self.partner(id)),
            };
            Some((property_made_for(self.old, label, name)?, now))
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
pub fn commons_component(table: &Table, label: &str) -> Option<Id> {
    general_component(label).map(|general| general.component).or_else(|| table.component(label)?.new_id)
}

/// The present id of a property of the Commons, by the label of its component and its name.
pub fn commons_property(table: &Table, label: &str, name: &str) -> Option<Id> {
    match general_component(label) {
        Some(general) => (general.name == name).then_some(general.property),
        None => table.property(label, name)?.new_id,
    }
}

/// The general component with this label.
pub(super) fn general_component(label: &str) -> Option<&'static GeneralComponent> {
    GENERAL.iter().find(|general| general.label.strip_prefix(COMMONS) == Some(label))
}
