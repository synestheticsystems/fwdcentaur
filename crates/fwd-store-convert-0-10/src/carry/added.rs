//! What a conversion writes into the new store beside what it carries there: events of its own making.
//! Nothing here draws a nonce or reads a clock, so that a second run makes the same events, and with them the
//! same ids.

use std::collections::{BTreeMap, BTreeSet};

use ankurah::proto::{AuthorId, Clock, Event, EventBody, EventId, Membership, Operation, OperationSet};
use ankurah::{ComponentId, EntityId, PropertyId, Value};

use super::change::{batch, last_writer_wins, WriteError, WrittenText};
use super::translation::CarriedRecord;

/// The last-writer-wins values that an event writes; none clears one.
pub type Entries = BTreeMap<PropertyId, Option<Value>>;

#[derive(Debug, Default, PartialEq)]
pub struct Added {
    /// The creation events of definitions, each after those that it names.
    pub definitions: Vec<Event>,
    /// One event more on a carried record, by the record, after all that it has.
    pub on_carried: BTreeMap<EntityId, Event>,
    /// The creation events of records whose rows come to stand in this order, after those of every carried one.
    pub in_order: Vec<Event>,
    /// The creation events of records whose rows may stand in any order, after those.
    pub in_any_order: Vec<Event>,
}

impl Added {
    /// The creation event of every record that is added.
    pub fn records(&self) -> impl Iterator<Item = &Event> {
        self.definitions.iter().chain(&self.in_order).chain(&self.in_any_order)
    }

    /// The events that `carried` has in the new store.
    pub fn events_of<'a>(&'a self, carried: &'a CarriedRecord) -> impl Iterator<Item = &'a Event> {
        carried.events.iter().map(|event| &event.new).chain(self.on_carried.get(&carried.new))
    }
}

/// What a record holds from its creation.
#[derive(Debug)]
pub struct NewRecord {
    pub entries: Entries,
    /// One text, with its property. An empty one is not written, and reads as missing.
    pub text: Option<(PropertyId, String)>,
    pub components: Vec<ComponentId>,
}

impl NewRecord {
    /// Its creation event, whose operations stand as Ankurah writes those of a record that is made through it.
    pub fn creation(&self, nonce: [u8; 32], timestamp: u64) -> Result<Event, WriteError> {
        let mut operations = vec![batch("lww", vec![last_writer_wins(&self.entries)?])];
        let text = self.text.as_ref().and_then(|(property, text)| WrittenText::default().replace(property, text));
        operations.extend(text.map(|change| batch("yrs", vec![change])));
        operations.extend(self.components.iter().map(|component| Operation::Membership(Membership::Add(*component))));
        Ok(Event::genesis_from_parts(nonce, timestamp, AuthorId::Unknown, OperationSet(operations)))
    }
}

/// One event more on `record`, which follows all of its events and writes `entries`.
pub fn update(record: &CarriedRecord, entries: &Entries, nonce: [u8; 32], timestamp: u64) -> Result<Event, WriteError> {
    let operations = OperationSet(vec![batch("lww", vec![last_writer_wins(entries)?])]);
    let body = EventBody::Update { nonce, timestamp, author: AuthorId::Unknown, operations };
    Ok(Event { entity_id: record.new, parent: head(record.events.iter().map(|event| &event.new)), body })
}

/// The head of a record that has `events`: those that no other of them follows.
pub fn head<'a>(events: impl Iterator<Item = &'a Event> + Clone) -> Clock {
    let followed: BTreeSet<&EventId> = events.clone().flat_map(|event| event.parent.ids()).collect();
    Clock::from_events(events.filter(|event| !followed.contains(&event.id())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::carry::change::entries_of;
    use crate::carry::translation::{CarriedEvent, Present};

    fn property(byte: u8) -> PropertyId {
        PropertyId::EntityId(EntityId::from_bytes([byte; 32]))
    }

    fn entries(string: &str) -> Entries {
        [(property(1), Some(Value::String(string.into()))), (property(2), None)].into()
    }

    fn new_record(text: &str) -> NewRecord {
        let components = [9, 8].map(|byte| ComponentId::EntityId(EntityId::from_bytes([byte; 32])));
        NewRecord { entries: entries("north"), text: Some((property(3), text.into())), components: components.into() }
    }

    #[test]
    fn a_creation_event_writes_the_values_and_the_text_and_adds_the_components_in_that_order() {
        let event = new_record("The tide turns.").creation([7; 32], 5).unwrap();
        event.validate_structure().unwrap();
        assert_eq!((event.nonce(), event.timestamp(), event.author()), (&[7; 32], 5, AuthorId::Unknown));
        let kinds = event.operations().0.iter().map(|operation| match operation {
            Operation::Backend { backend, operations } => (backend.as_str(), operations.len()),
            Operation::Membership(_) => ("component", 1),
        });
        assert_eq!(kinds.collect::<Vec<_>>(), [("lww", 1), ("yrs", 1), ("component", 1), ("component", 1)]);
        let written: Vec<_> = event.operations().backend_operations("lww").map(entries_of).collect();
        assert_eq!(written, [entries("north")]);
        assert_eq!(Present::of([&event]).text(&property(3)).as_deref(), Some("The tide turns."));
    }

    #[test]
    fn an_empty_text_is_not_written() {
        let event = new_record("").creation([7; 32], 5).unwrap();
        assert_eq!(event.operations().backend_operations("yrs").count(), 0);
    }

    #[test]
    fn one_event_more_follows_each_of_a_records_last_events() {
        let creation = new_record("").creation([7; 32], 5).unwrap();
        let carried = |new: Event| CarriedEvent { old: crate::carry::c8df01cc::shapes::Id32([0; 32]), new };
        let mut record = CarriedRecord {
            old: crate::carry::c8df01cc::shapes::Id32([0; 32]),
            new: creation.entity_id,
            events: vec![carried(creation)],
        };
        let parted = [1, 2].map(|nonce| update(&record, &entries("east"), [nonce; 32], 6).unwrap());
        assert_eq!(parted[0].parent, Clock::from_events([&record.events[0].new]));
        record.events.extend(parted.clone().map(carried));
        let joined = update(&record, &entries("west"), [3; 32], 7).unwrap();
        assert_eq!((joined.entity_id, joined.generation()), (record.new, 3));
        assert_eq!(joined.parent, Clock::from_events(&parted));
    }
}
