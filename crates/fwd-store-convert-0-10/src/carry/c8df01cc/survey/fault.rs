//! What reading a store can find wrong with it.

use std::fmt;
use std::mem::discriminant;

use crate::carry::by_sort::write_by_sort;
use crate::carry::c8df01cc::shapes::{Id32, ModelId, PropertyId, ShapeError};

/// Two parts of a store that do not agree. Ankurah writes no such store, so one means that the file
/// was damaged, or that the shapes it was read through are not its own.
#[derive(Debug, thiserror::Error)]
pub enum Fault {
    #[error("event {event} is stored twice")]
    EventStoredTwice { event: Id32 },
    #[error("event {event} is stored under an id that is not its hash, {computed}")]
    EventIdNotItsHash { event: Id32, computed: Id32 },
    #[error("creation event {event} is stored for record {record}, whose id is not its own")]
    CreationIdNotItsRecords { event: Id32, record: Id32 },
    #[error("creation event {event} names a parent")]
    CreationWithParent { event: Id32 },
    #[error("update event {event} names no parent")]
    UpdateWithoutParent { event: Id32 },
    #[error("record {record} has no event")]
    RecordWithoutEvents { record: Id32 },
    #[error("record {record} has {creations} creation events, where the first of its events must be its only one")]
    NotOneCreation { record: Id32, creations: usize },
    #[error("record {record} has {events} event(s) and no state")]
    EventsWithoutRecord { record: Id32, events: usize },
    #[error("event {event} names a parent, {parent}, that is no event of its record")]
    ParentNotOfTheRecord { event: Id32, parent: Id32 },
    #[error("event {event} gives its parent {parent} generation {claimed}, and it has generation {known}")]
    ParentGenerationDiffers { event: Id32, parent: Id32, claimed: u32, known: u32 },
    #[error("record {record} has the head {head}, which is not those of its events that none of them follows")]
    HeadIsNotTheTips { record: Id32, head: String },
    #[error("record {record} is added twice to the component {component:?}")]
    ComponentAddedTwice { record: Id32, component: ModelId },
    #[error("record {record} is stored as in other components than its events add it to")]
    StoredMembershipsDiffer { record: Id32 },
    #[error("record {record} is stored as in a component, and has no state")]
    MembershipOfNoRecord { record: Id32 },
    #[error("the table of the component {component:?} does not hold each record in that component once and no other")]
    RowsAreNotTheMembers { component: ModelId },
    #[error("the state of definition {record}: {error}")]
    CatalogStateDoesNotDecode { record: Id32, error: ShapeError },
    #[error("definition {record} has no {lacking}")]
    CatalogValueMissing { record: Id32, lacking: &'static str },
    #[error("the state of record {record}: {error}")]
    StateDoesNotDecode { record: Id32, error: ShapeError },
    #[error("a change in event {event}: {error}")]
    ChangeDoesNotDecode { event: Id32, error: ShapeError },
    #[error("record {record} has a value for {property}, which none of its events writes")]
    PresentValueNeverWritten { record: Id32, property: PropertyId },
    #[error("record {record} has no entry for {property}, which one of its events writes")]
    WrittenValueNotPresent { record: Id32, property: PropertyId },
    #[error("record {record} has another value for {property} than the last write of it gives")]
    PresentValueDiffers { record: Id32, property: PropertyId },
    #[error("record {record} names event {named} at generation {generation} as the last write of {property}, which is {writer}")]
    PresentWriterDiffers { record: Id32, property: PropertyId, named: Id32, generation: u32, writer: Id32 },
}

/// Every fault of a store, in the order they were found.
#[derive(Debug, Default)]
pub struct Faults(pub Vec<Fault>);

impl Faults {
    pub(super) fn add(&mut self, fault: Fault) {
        self.0.push(fault);
    }

    pub(super) fn into_result(self) -> Result<(), Self> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(self)
        }
    }
}

impl fmt::Display for Faults {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_by_sort(f, &self.0, |a, b| discriminant(a) == discriminant(b))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_names_each_sort_of_fault_once_with_how_many_more_there_are() {
        let mut faults = Faults::default();
        let id = |byte| Id32([byte; 32]);
        faults.add(Fault::EventStoredTwice { event: id(1) });
        faults.add(Fault::RecordWithoutEvents { record: id(2) });
        faults.add(Fault::EventStoredTwice { event: id(3) });
        let first = format!("  event {} is stored twice, and 1 more such", id(1));
        assert_eq!(faults.to_string(), format!("{first}\n  record {} has no event", id(2)));
    }
}
