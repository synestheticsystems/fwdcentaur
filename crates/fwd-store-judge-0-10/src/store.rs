//! A store as the judge holds it: its events, its records with what they hold at present, its catalog
//! and the order of its tables. The old store and the new one are read into the same shape, each by a
//! reader of its own format, so that they can be compared.

use std::collections::{BTreeMap, BTreeSet, HashMap};

mod catalog;
mod file;
mod format;
mod id;
mod text;
mod value;

pub use catalog::Catalog;
pub use file::{name_of_row, Column, ColumnKind, FileError, StoreFile, PROPERTY_COLUMNS, SIDECARS};
#[cfg(test)]
pub use file::{EventRow, RowPlaces, StoreWriter};
#[cfg(test)]
pub use format::Writing;
pub use format::{property_of_column, read, Format, NewFormat, OldFormat};
pub use id::Id;
pub use text::{Edit, TextChange, TextError, Texts};
pub use value::{BuiltInComponent, BuiltInProperty, Component, Entries, Property, Value, Values, Written};

/// Events with the generation each stands at: the parents of an event, or the head of a record.
pub type Clock = Vec<(u32, Id)>;

/// One stored change to one record.
#[derive(Clone, Debug)]
pub struct Event {
    pub id: Id,
    /// The id that the format's rule gives for what the event says.
    pub hash: Id,
    pub record: Id,
    pub nonce: [u8; 32],
    /// Milliseconds since the epoch.
    pub timestamp: u64,
    pub origin: Origin,
    pub parents: Clock,
    pub operations: Vec<Operation>,
    pub names_author: bool,
    pub attested: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// The record's first event. In the old format it names the root of the system that the record was
    /// made in, unless it is that root's own or was made outside a node; the new format has no root.
    Creation {
        root: Option<Id>,
    },
    Update,
}

#[derive(Clone, Debug)]
pub enum Operation {
    /// The record comes to be in the component.
    Membership(Component),
    /// A batch of last-writer-wins changes.
    Changes(Vec<Entries>),
    /// A batch of changes to collaborative texts.
    Edits(Vec<TextChange>),
}

impl Event {
    /// One above the greatest generation among the parents.
    pub fn generation(&self) -> u32 {
        self.parents.iter().map(|(generation, _)| *generation).max().unwrap_or(0).saturating_add(1)
    }

    pub fn is_creation(&self) -> bool {
        matches!(self.origin, Origin::Creation { .. })
    }

    pub fn memberships(&self) -> impl Iterator<Item = Component> + '_ {
        self.operations.iter().filter_map(|operation| match operation {
            Operation::Membership(component) => Some(*component),
            Operation::Changes(_) | Operation::Edits(_) => None,
        })
    }

    /// Every last-writer-wins entry, a cleared one too, in the order the event has them.
    pub fn entries(&self) -> impl Iterator<Item = (&Property, &Option<Value>)> {
        self.operations
            .iter()
            .flat_map(|operation| match operation {
                Operation::Changes(changes) => changes.as_slice(),
                Operation::Membership(_) | Operation::Edits(_) => &[],
            })
            .flatten()
    }

    pub fn text_changes(&self) -> impl Iterator<Item = &TextChange> {
        self.operations.iter().flat_map(|operation| match operation {
            Operation::Edits(edits) => edits.as_slice(),
            Operation::Membership(_) | Operation::Changes(_) => &[],
        })
    }
}

/// What a record holds at present, as the store keeps it beside the events.
#[derive(Clone, Debug, Default)]
pub struct State {
    pub head: Clock,
    pub values: Values,
    pub texts: BTreeMap<Id, String>,
    /// The log of edits that the texts are kept as, and its bytes; empty where the record has none.
    pub edit: Edit,
    pub text_bytes: Vec<u8>,
    pub attested: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Record {
    /// The record's events by where they stand in the store, a parent always before its child.
    pub events: Vec<usize>,
    /// The components its events add it to.
    pub components: BTreeSet<Component>,
    /// Missing where the store has events of the record alone, which is a fault.
    pub state: Option<State>,
}

impl Record {
    pub fn value(&self, property: Property) -> Option<&Value> {
        self.state.as_ref()?.values.get(&property)?.value.as_ref()
    }
}

/// The table the engine keeps for a component: its name, and the ids of its rows in their order.
#[derive(Clone, Debug)]
pub struct ComponentTable {
    pub name: String,
    pub ids: Vec<Id>,
}

pub struct Store {
    /// In the order they were stored.
    pub events: Vec<Event>,
    pub records: BTreeMap<Id, Record>,
    pub tables: BTreeMap<Component, ComponentTable>,
    /// The records that the engine lists as in each component.
    pub memberships: BTreeMap<Component, BTreeSet<Id>>,
    pub catalog: Catalog,
    by_id: HashMap<Id, usize>,
}

impl Store {
    pub fn new(
        events: Vec<Event>,
        states: BTreeMap<Id, State>,
        tables: BTreeMap<Component, ComponentTable>,
        memberships: BTreeMap<Component, BTreeSet<Id>>,
    ) -> Self {
        let mut records: BTreeMap<Id, Record> = BTreeMap::new();
        for (id, state) in states {
            records.entry(id).or_default().state = Some(state);
        }
        for (at, event) in events.iter().enumerate() {
            let record = records.entry(event.record).or_default();
            record.events.push(at);
            record.components.extend(event.memberships());
        }
        for record in records.values_mut() {
            record.events.sort_by_key(|at| (events[*at].generation(), events[*at].id));
        }
        let by_id = events.iter().enumerate().map(|(at, event)| (event.id, at)).collect();
        let catalog = Catalog::of(&records);
        Self { events, records, tables, memberships, catalog, by_id }
    }

    pub fn event(&self, id: Id) -> Option<&Event> {
        self.by_id.get(&id).map(|at| &self.events[*at])
    }

    /// The record's events, a parent always before its child, and those of one generation by their ids:
    /// of two that write one property, the later one here is the one whose value stands.
    pub fn events_of<'a>(&'a self, record: &'a Record) -> impl Iterator<Item = &'a Event> + 'a {
        record.events.iter().map(|at| &self.events[*at])
    }

    /// The event and every one before it on the branches that lead to it, in the order of `events_of`.
    pub fn history<'a>(&'a self, event: &'a Event) -> impl Iterator<Item = &'a Event> + 'a {
        let mut history = BTreeMap::new();
        let mut waiting = vec![event];
        while let Some(event) = waiting.pop() {
            if history.insert((event.generation(), event.id), event).is_none() {
                waiting.extend(event.parents.iter().filter_map(|(_, parent)| self.event(*parent)));
            }
        }
        history.into_values()
    }

    pub fn creation_of<'a>(&'a self, record: &'a Record) -> Option<&'a Event> {
        self.events_of(record).find(|event| event.is_creation())
    }

    /// Whether the record was made in a node, by whose system root its creation event says so. The
    /// Commons' own definitions were made outside one.
    pub fn made_in_a_node(&self, id: Id) -> bool {
        let creation = self.records.get(&id).and_then(|record| self.creation_of(record));
        creation.is_some_and(|event| matches!(event.origin, Origin::Creation { root: Some(_) }))
    }
}
