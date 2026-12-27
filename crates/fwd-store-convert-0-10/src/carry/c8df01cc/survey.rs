//! What a store holds, read once and indexed: its records with their events in causal order, and its
//! catalog of definitions as the catalog's own records state it. A survey is only had of a store
//! whose parts agree with each other: each disagreement is a [`Fault`], and one refuses the store.

mod catalog;
mod fault;
mod known;
mod present;
mod text;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

pub use catalog::{Catalog, ComponentName, Declaration, ModelDef, PropertyDef};
pub use fault::{Fault, Faults};
pub use known::{FixedWords, Holders, Known, PlacedKinds, StoredWords, Unknown, UnknownKinds};
pub use present::Write;
pub use text::StateTextError;

use super::shapes::{
    decode_lww_state, event_id, Clock, CommittedEntry, EventBody, Id32, Membership, ModelId, Operation, PropertyId,
    ShapeError, SystemModel, Value,
};
use super::store::{OldStore, StoreError, StoredEvent, StoredState};

/// One record: its state and its events, parents before children.
#[derive(Debug)]
pub struct Record {
    pub id: Id32,
    pub state: StoredState,
    /// Its present last-writer-wins values, each with the write that set it.
    pub present: BTreeMap<PropertyId, CommittedEntry>,
    /// Sorted by generation, then by the order the store wrote them.
    pub events: Vec<StoredEvent>,
    /// The generation of each event, by event id: 1 for the creation event, else one above its highest parent.
    pub generations: HashMap<Id32, u32>,
    /// The components this record's events add it to, in the order they add them.
    pub memberships: Vec<ModelId>,
    /// Every last-writer-wins value its events write, in the order of the events.
    pub writes: Vec<Write>,
}

impl Record {
    pub fn genesis(&self) -> &StoredEvent {
        &self.events[0]
    }

    /// Which built-in kind of record this is, if its creation event adds it to exactly one built-in component.
    pub fn system_model(&self) -> Option<SystemModel> {
        match memberships_of(&self.genesis().body).as_slice() {
            [ModelId::System(system)] => Some(*system),
            _ => None,
        }
    }

    /// The value `property` has now: none where it was never written, and none where it was cleared.
    pub fn value(&self, property: &PropertyId) -> Option<&Value> {
        self.present.get(property)?.value.as_ref()
    }

    /// The time that its event `event` bears.
    ///
    /// # Panics
    /// Where it is no event of the record. The one that a present value names as its writer is.
    pub fn time_of(&self, event: &Id32) -> u64 {
        self.events.iter().find(|of| of.id == *event).expect("an event of the record").body.timestamp()
    }

    /// The events of the record that `event` follows, whatever stands between them. Generations do not
    /// tell: of two events on different branches one can have the lower generation and not come before.
    pub fn before(&self, event: &Id32) -> HashSet<Id32> {
        let parents: HashMap<&Id32, &Clock> = self.events.iter().map(|event| (&event.id, &event.parent)).collect();
        let mut before = HashSet::new();
        let mut open = vec![event];
        while let Some(event) = open.pop() {
            open.extend(parents[event].0.iter().map(|(_, parent)| parent).filter(|parent| before.insert(**parent)));
        }
        before
    }
}

pub fn memberships_of(body: &EventBody) -> Vec<ModelId> {
    body.operations()
        .iter()
        .filter_map(|operation| match operation {
            Operation::Membership(Membership::Add(model)) => Some(*model),
            Operation::Backend { .. } => None,
        })
        .collect()
}

#[derive(Debug, thiserror::Error)]
pub enum SurveyError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("the store does not agree with itself:\n{0}")]
    Unsound(Faults),
}

#[derive(Debug)]
pub struct Survey {
    /// In the order the store first wrote them.
    pub records: Vec<Record>,
    pub index: HashMap<Id32, usize>,
    pub catalog: Catalog,
    /// The materialized table of each component, in the order the store made them.
    pub tables: Vec<Table>,
}

/// A component's materialized table.
#[derive(Debug)]
pub struct Table {
    pub component: ModelId,
    /// The records that have a row in it, in the order of the rows, which is that of their last writes.
    pub rows: Vec<Id32>,
}

impl Survey {
    pub fn record(&self, id: &Id32) -> Option<&Record> {
        self.index.get(id).map(|i| &self.records[*i])
    }

    /// The greatest time that an event of the store bears. That need not be the one that was stored last: each
    /// says the time of whoever made it. None where the store holds no event.
    pub fn latest_time(&self) -> Option<u64> {
        self.records.iter().flat_map(|record| &record.events).map(|event| event.body.timestamp()).max()
    }

    pub fn event_count(&self) -> usize {
        self.records.iter().map(|record| record.events.len()).sum()
    }

    /// Reads the whole store. Every fault of it is looked for before it is refused.
    pub fn read(store: &OldStore) -> Result<Self, SurveyError> {
        let mut faults = Faults::default();
        let mut by_record = events_by_record(store.events()?, &mut faults);

        let mut records = Vec::new();
        let mut index = HashMap::new();
        for state in store.states()? {
            let Some(events) = by_record.remove(&state.id) else {
                faults.add(Fault::RecordWithoutEvents { record: state.id });
                continue;
            };
            index.insert(state.id, records.len());
            records.push(record(state, events, &mut faults));
        }
        for (record, events) in by_record {
            faults.add(Fault::EventsWithoutRecord { record, events: events.len() });
        }
        check_stored_memberships(&records, store.memberships()?, &mut faults);
        let catalog = Catalog::of(&records, &mut faults);
        let names = store.table_names()?.into_iter();
        let tables = names.map(|(component, name)| Ok(Table { component, rows: store.rows_of(&name)? }));
        let tables = tables.collect::<Result<Vec<_>, StoreError>>()?;
        check_rows(&records, &tables, &mut faults);
        faults.into_result().map_err(SurveyError::Unsound)?;
        Ok(Self { records, index, catalog, tables })
    }
}

/// The events of each record, each event checked by itself.
fn events_by_record(events: Vec<StoredEvent>, faults: &mut Faults) -> BTreeMap<Id32, Vec<StoredEvent>> {
    let mut by_record: BTreeMap<Id32, Vec<StoredEvent>> = BTreeMap::new();
    let mut seen = HashSet::new();
    for event in events {
        if !seen.insert(event.id) {
            faults.add(Fault::EventStoredTwice { event: event.id });
        }
        let computed = event_id(&event.entity_id, &event.parent, &event.body);
        if computed != event.id {
            faults.add(Fault::EventIdNotItsHash { event: event.id, computed });
        }
        match (event.body.is_genesis(), event.parent.0.is_empty()) {
            (true, true) if event.entity_id != event.id => {
                faults.add(Fault::CreationIdNotItsRecords { event: event.id, record: event.entity_id })
            }
            (true, true) | (false, false) => {}
            (true, false) => faults.add(Fault::CreationWithParent { event: event.id }),
            (false, true) => faults.add(Fault::UpdateWithoutParent { event: event.id }),
        }
        by_record.entry(event.entity_id).or_default().push(event);
    }
    by_record
}

/// One record of its state and its events, of which there is at least one, checked against each other.
fn record(state: StoredState, mut events: Vec<StoredEvent>, faults: &mut Faults) -> Record {
    let id = state.id;
    let generations = generations(&events, faults);
    events.sort_by_key(|event| (generations[&event.id], event.row));
    let creations = events.iter().filter(|event| event.body.is_genesis()).count();
    if creations != 1 || !events[0].body.is_genesis() {
        faults.add(Fault::NotOneCreation { record: id, creations });
    }
    check_head(&state, &events, &generations, faults);
    let mut memberships = Vec::new();
    for component in events.iter().flat_map(|event| memberships_of(&event.body)) {
        if memberships.contains(&component) {
            faults.add(Fault::ComponentAddedTwice { record: id, component });
        } else {
            memberships.push(component);
        }
    }
    let writes = present::writes_of(&events, &generations, faults);
    let present = match lww_state(&state) {
        Ok(present) => {
            present::check(&id, &present, &writes, faults);
            present
        }
        Err(error) => {
            let is_definition = matches!(memberships_of(&events[0].body).as_slice(), [ModelId::System(_)]);
            faults.add(match is_definition {
                true => Fault::CatalogStateDoesNotDecode { record: id, error },
                false => Fault::StateDoesNotDecode { record: id, error },
            });
            BTreeMap::new()
        }
    };
    Record { id, state, present, events, generations, memberships, writes }
}

/// A record's last-writer-wins state: empty if it has no such buffer.
fn lww_state(state: &StoredState) -> Result<BTreeMap<PropertyId, CommittedEntry>, ShapeError> {
    match state.buffers.iter().find(|(backend, _)| backend == "lww") {
        Some((_, buffer)) => Ok(decode_lww_state(buffer)?.into_iter().collect()),
        None => Ok(BTreeMap::new()),
    }
}

/// Each event's generation, checked against what its children claim for it.
fn generations(events: &[StoredEvent], faults: &mut Faults) -> HashMap<Id32, u32> {
    // Every parent claim carries the parent's generation, so an event's own is one above its
    // highest claim. Then each claim is checked against the generation its target worked out.
    let generations: HashMap<Id32, u32> = events
        .iter()
        .map(|event| (event.id, if event.body.is_genesis() { 1 } else { event.parent.child_generation() }))
        .collect();
    for event in events {
        for (claimed, parent) in &event.parent.0 {
            match generations.get(parent) {
                None => faults.add(Fault::ParentNotOfTheRecord { event: event.id, parent: *parent }),
                Some(known) if known != claimed => faults.add(Fault::ParentGenerationDiffers {
                    event: event.id,
                    parent: *parent,
                    claimed: *claimed,
                    known: *known,
                }),
                Some(_) => {}
            }
        }
    }
    generations
}

/// The head must be the events no other event of the record names as a parent, each with its generation.
fn check_head(state: &StoredState, events: &[StoredEvent], generations: &HashMap<Id32, u32>, faults: &mut Faults) {
    let named: BTreeSet<Id32> = events.iter().flat_map(|event| event.parent.0.iter().map(|(_, id)| *id)).collect();
    let mut tips: Vec<(u32, Id32)> = events
        .iter()
        .filter(|event| !named.contains(&event.id))
        .map(|event| (generations[&event.id], event.id))
        .collect();
    tips.sort_by_key(|(_, id)| *id);
    if Clock(tips) != state.head {
        faults.add(Fault::HeadIsNotTheTips { record: state.id, head: state.head.to_json() });
    }
}

/// The engine's own list of which record is in which component must say what the events say.
fn check_stored_memberships(records: &[Record], stored: Vec<(Id32, ModelId)>, faults: &mut Faults) {
    let mut by_record: BTreeMap<Id32, BTreeSet<ModelId>> = BTreeMap::new();
    for (record, component) in stored {
        by_record.entry(record).or_default().insert(component);
    }
    for record in records {
        let added: BTreeSet<ModelId> = record.memberships.iter().copied().collect();
        if by_record.remove(&record.id).unwrap_or_default() != added {
            faults.add(Fault::StoredMembershipsDiffer { record: record.id });
        }
    }
    for record in by_record.into_keys() {
        faults.add(Fault::MembershipOfNoRecord { record });
    }
}

/// The engine writes a record's row with each write of its state, in the table of every component the record is
/// in. So a component with a member has a table, whose rows are its members, each once.
fn check_rows(records: &[Record], tables: &[Table], faults: &mut Faults) {
    let mut members: BTreeMap<ModelId, BTreeSet<Id32>> = BTreeMap::new();
    for record in records {
        for component in &record.memberships {
            members.entry(*component).or_default().insert(record.id);
        }
    }
    for Table { component, rows } in tables {
        let members = members.remove(component).unwrap_or_default();
        let of_records: BTreeSet<Id32> = rows.iter().copied().collect();
        if of_records.len() != rows.len() || of_records != members {
            faults.add(Fault::RowsAreNotTheMembers { component: *component });
        }
    }
    for component in members.into_keys() {
        faults.add(Fault::RowsAreNotTheMembers { component });
    }
}

#[cfg(test)]
mod tests;
