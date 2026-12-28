//! The fixture's store carried over in memory, for the tests of the comparison: every record that must
//! be, by the rules the comparison is of, written out here a second time. Its ids are made up, since the
//! comparison takes none of them for a hash. A test makes one thing wrong in its events and has the states
//! and the tables follow, or makes it wrong in a state alone.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use sha2::{Digest, Sha256};
use yrs::{ReadTxn, Text, Transact};

use crate::comparison::{compare, Comparison};
use crate::definitions::{DefinitionTable, GENERAL};
use crate::findings::{Check, Finding, Findings, Side};
use crate::store::{
    read, Clock, Component, ComponentTable, Edit, Entries, Event, Id, OldFormat, Operation, Origin, Property, State,
    Store, StoreFile, TextChange, Texts, Value, Written,
};

mod adding;
mod carrying;

pub use adding::added;

pub static OLD: LazyLock<Store> = LazyLock::new(|| fixture("migrated"));

/// The fixture's store of before fwd's own migration ran on it, which does not define the mark.
pub static UNMIGRATED: LazyLock<Store> = LazyLock::new(|| fixture("unmigrated"));

/// One of the data folders of the fixture.
pub fn fixture_folder(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/store-c8df01cc").join(name)
}

fn fixture(folder: &str) -> Store {
    let path = fixture_folder(folder);
    let mut findings = Findings::default();
    let file = StoreFile::open(&path.join("store.sqlite")).unwrap();
    let store = read::<OldFormat>(&file, Side::Old, &mut findings).unwrap();
    assert!(findings.are_none(), "{:?}", findings.into_parts().0);
    store
}

pub static TABLE: LazyLock<DefinitionTable> =
    LazyLock::new(|| DefinitionTable::read(include_bytes!("../definitions/definitions.tsv")).unwrap());

/// Compares `new` with `old` and gives what was found.
pub fn judged(old: &Store, new: &Store) -> (Vec<Finding>, BTreeMap<String, u64>, Comparison) {
    let mut findings = Findings::default();
    let comparison = compare(old, new, &TABLE, &mut findings);
    let (found, counts) = findings.into_parts();
    (found, counts, comparison)
}

/// The checks that do not hold for `new` as what `old` has become.
pub fn faults(old: &Store, new: &Store) -> BTreeSet<Check> {
    judged(old, new).0.into_iter().map(|finding| finding.check).collect()
}

/// The checks that do not hold once `change` is made to the events of the new store, whose states and
/// tables follow them.
pub fn faults_after(change: impl FnOnce(&mut Events)) -> BTreeSet<Check> {
    let mut new = carried(&OLD);
    change(&mut new);
    faults(&OLD, &new.store())
}

/// The old record that has `text` for its title, its handle or its path.
pub fn record(text: &str) -> Id {
    let names = ["title", "handle", "path", "note"];
    let named = |property: &Property| {
        let name = OLD.catalog.name_of(*property);
        names.iter().any(|end| name.ends_with(&format!(".{end}")))
    };
    let mut records = OLD.records.iter().filter(|(_, record)| {
        let mut values = record.state.iter().flat_map(|state| &state.values);
        values
            .any(|(property, written)| written.value.as_ref().and_then(Value::as_text) == Some(text) && named(property))
    });
    *records.next().unwrap().0
}

/// A store as its events alone, each table in the order given or, where none is, in that of the events.
pub struct Events {
    pub events: Vec<Event>,
    pub order: BTreeMap<Component, Vec<Id>>,
}

impl Events {
    pub fn of(store: &Store) -> Self {
        let order = store.tables.iter().map(|(component, table)| (*component, table.ids.clone())).collect();
        Self { events: store.events.clone(), order }
    }

    /// The store that these events give.
    pub fn store(&self) -> Store {
        let events = self.events.clone();
        let mut by_record: BTreeMap<Id, Vec<&Event>> = BTreeMap::new();
        let mut members: BTreeMap<Component, Vec<Id>> = BTreeMap::new();
        for event in &self.events {
            by_record.entry(event.record).or_default().push(event);
            for component in event.memberships() {
                members.entry(component).or_default().push(event.record);
            }
        }
        let states = by_record.into_iter().map(|(id, events)| (id, state(events))).collect();
        let table = |(component, members): (Component, Vec<Id>)| {
            let given = self.order.get(&component).into_iter().flatten().filter(|id| members.contains(id)).copied();
            let mut ids: Vec<Id> = given.collect();
            ids.extend(members.iter().filter(|id| !ids.contains(id)).copied().collect::<Vec<_>>());
            (component, ComponentTable { name: format!("{component:?}"), ids })
        };
        let memberships = members.iter().map(|(component, ids)| (*component, ids.iter().copied().collect())).collect();
        Store::new(events, states, members.into_iter().map(table).collect(), memberships)
    }

    pub fn event(&mut self, id: Id) -> &mut Event {
        self.events.iter_mut().find(|event| event.id == id).unwrap()
    }

    /// One event more on a record, after the event `parent`, that sets `entries`.
    pub fn event_after(&mut self, parent: Id, entries: Entries) -> Event {
        let parent = self.event(parent);
        Event {
            record: parent.record,
            origin: Origin::Update,
            parents: vec![(parent.generation(), parent.id)],
            operations: vec![Operation::Changes(vec![entries])],
            ..creation(Id([9; 32]))
        }
    }

    /// Takes the record out of the component, in the one event that adds it.
    pub fn take_out(&mut self, record: Id, component: Component) {
        let is_it = |does: &Operation| matches!(does, Operation::Membership(added) if *added == component);
        let of_the_record = self.events.iter_mut().filter(|event| event.record == record);
        let mut adding = of_the_record.filter(|event| event.operations.iter().any(is_it));
        adding.next().unwrap().operations.retain(|does| !is_it(does));
        assert!(adding.next().is_none(), "two events add {record} to {component:?}");
    }

    /// Changes the values that events set under `property`, by event, a cleared one too.
    pub fn values(&mut self, property: Id) -> impl Iterator<Item = (Id, &mut Option<Value>)> {
        self.events.iter_mut().flat_map(move |event| {
            let id = event.id;
            let entries = event.operations.iter_mut().filter_map(|operation| match operation {
                Operation::Changes(changes) => Some(changes.iter_mut().flatten()),
                _ => None,
            });
            entries
                .flatten()
                .filter(move |(key, _)| **key == Property::Defined(property))
                .map(move |(_, value)| (id, value))
        })
    }
}

fn state(mut events: Vec<&Event>) -> State {
    events.sort_by_key(|event| (event.generation(), event.id));
    let texts = Texts::new();
    let mut state = State::default();
    let named: BTreeSet<Id> = events.iter().flat_map(|event| &event.parents).map(|(_, id)| *id).collect();
    for event in &events {
        for (property, value) in event.entries() {
            let written = Written { value: value.clone(), generation: event.generation(), event: event.id };
            state.values.insert(*property, written);
        }
        for change in event.text_changes() {
            texts.apply(&change.bytes).unwrap();
        }
        if !named.contains(&event.id) {
            state.head.push((event.generation(), event.id));
        }
    }
    state.head.sort_by_key(|(_, id)| *id);
    state.texts = texts.read().unwrap();
    if !state.texts.is_empty() {
        state.text_bytes = texts.state();
        state.edit = Edit::read(&state.text_bytes).unwrap();
    }
    state
}

/// The old store's events as they must be carried, with all that the new store gets besides.
pub fn carried(old: &Store) -> Events {
    let carrying = carrying::Carrying::of(old);
    let mut new = carrying.events();
    carrying.add_to(&mut new);
    new
}

/// The old store's events as they must be carried, and what else the new store holds before anything is
/// added to it: the definitions of the Commons' mint.
pub fn carried_alone(old: &Store) -> Events {
    carrying::Carrying::of(old).events()
}

/// The new id made up for an old record or event.
pub fn partner(old: Id) -> Id {
    Id(Sha256::digest([b"carried".as_slice(), &old.0].concat()).into())
}

pub fn own_property(store: &Store, label: &str, name: &str) -> Id {
    let component = store.catalog.labelled(label).find(|id| store.catalog.property_of(*id, name).is_some()).unwrap();
    store.catalog.property_of(component, name).unwrap()
}

/// What fwd's own component with this label has become.
pub fn new_component(label: &str) -> Component {
    Component::Defined(partner(OLD.catalog.labelled(label).next().unwrap()))
}

/// What the report calls the component of the old store with this label.
pub fn component_name(label: &str) -> String {
    OLD.catalog.name_of_component(Component::Defined(OLD.catalog.labelled(label).next().unwrap()))
}

/// What a property of fwd's own that did not move has become.
pub fn new_property(label: &str, name: &str) -> Property {
    Property::Defined(partner(own_property(&OLD, label, name)))
}

/// The general component whose property is called `name`, and that property.
pub fn general(name: &str) -> (Id, Id) {
    let general = GENERAL.iter().find(|general| general.name == name).unwrap();
    (general.component, general.property)
}

/// The present id of a component that the Commons minted for the old stores already, by its old label.
pub fn commons_component(label: &str) -> Id {
    TABLE.component(label).unwrap().new_id.unwrap()
}

/// The present id of a property that the Commons minted for the old stores already, by the old label of its
/// component.
pub fn commons(label: &str, name: &str) -> Id {
    TABLE.property(label, name).unwrap().new_id.unwrap()
}

/// The first change of last-writer-wins values that the event makes.
pub fn entries(event: &mut Event) -> &mut Entries {
    let changes = event.operations.iter_mut().find_map(|operation| match operation {
        Operation::Changes(changes) => Some(changes),
        _ => None,
    });
    &mut changes.unwrap()[0]
}

/// The creation event of a new record that does nothing yet.
pub fn creation(id: Id) -> Event {
    Event {
        id,
        hash: id,
        record: id,
        nonce: partner(id).0,
        timestamp: 0,
        origin: Origin::Creation { root: None },
        parents: Clock::new(),
        operations: Vec::new(),
        names_author: false,
        attested: false,
    }
}

/// Makes the description in `document` say `text`, and gives the edit where there is one to make.
pub fn rewrite(document: &yrs::Doc, text: &str) -> Option<TextChange> {
    let key = general("description").1.to_string();
    let description = document.get_or_insert_text(key.as_str());
    let mut transaction = document.transact_mut();
    let before = transaction.state_vector();
    let length = description.len(&transaction);
    if length == 0 && text.is_empty() {
        return None;
    }
    description.remove_range(&mut transaction, 0, length);
    description.insert(&mut transaction, 0, text);
    drop(transaction);
    Some(TextChange::read(document.transact().encode_diff_v2(&before)).unwrap())
}

/// The edit that writes `text` as a new text under `key`.
pub fn text_written(key: Id, text: &str) -> TextChange {
    let document = yrs::Doc::with_client_id(1);
    let place = document.get_or_insert_text(key.to_string().as_str());
    place.insert(&mut document.transact_mut(), 0, text);
    let edit = document.transact().encode_diff_v2(&yrs::StateVector::default());
    TextChange::read(edit).unwrap()
}

fn sorted(mut clock: Clock) -> Clock {
    clock.sort_by_key(|(_, id)| *id);
    clock
}
