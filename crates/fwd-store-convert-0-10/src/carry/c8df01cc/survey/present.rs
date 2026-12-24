//! A record's present last-writer-wins values against the events that wrote them.

use std::collections::{BTreeMap, HashMap};

use super::{Fault, Faults};
use crate::carry::c8df01cc::shapes::{decode_lww_diff, CommittedEntry, Id32, Operation, PropertyId, Value, WriteRank};
use crate::carry::c8df01cc::store::StoredEvent;

/// One event's write of one last-writer-wins property; none is a value cleared.
#[derive(Debug, Clone)]
pub struct Write {
    pub property: PropertyId,
    pub value: Option<Value>,
    pub event: Id32,
    pub generation: u32,
}

/// Every last-writer-wins value `events` write, in their order.
pub(super) fn writes_of(events: &[StoredEvent], generations: &HashMap<Id32, u32>, faults: &mut Faults) -> Vec<Write> {
    let mut writes = Vec::new();
    for event in events {
        for operation in event.body.operations() {
            let Operation::Backend { backend, operations } = operation else { continue };
            if backend != "lww" {
                continue;
            }
            for change in operations {
                match decode_lww_diff(&change.diff) {
                    Ok(changes) => writes.extend(changes.into_iter().map(|(property, value)| Write {
                        property,
                        value,
                        event: event.id,
                        generation: generations[&event.id],
                    })),
                    Err(error) => faults.add(Fault::ChangeDoesNotDecode { event: event.id, error }),
                }
            }
        }
    }
    writes
}

/// Ankurah ranks the writes of a property by generation and then by event id
/// (`core/src/property/backend/lww.rs`). The highest gives the present value and is named as its
/// writer; of two in one event, the later one stands.
pub(super) fn check(
    record: &Id32,
    present: &BTreeMap<PropertyId, CommittedEntry>,
    writes: &[Write],
    faults: &mut Faults,
) {
    let record = *record;
    let mut last: BTreeMap<PropertyId, &Write> = BTreeMap::new();
    for write in writes {
        let highest = last.entry(write.property).or_insert(write);
        if (write.generation, write.event) >= (highest.generation, highest.event) {
            *highest = write;
        }
    }
    for (property, CommittedEntry { value, rank }) in present {
        let property = *property;
        let Some(write) = last.remove(&property) else {
            faults.add(Fault::PresentValueNeverWritten { record, property });
            continue;
        };
        if *rank != (WriteRank { generation: write.generation, event_id: write.event }) {
            faults.add(Fault::PresentWriterDiffers {
                record,
                property,
                named: rank.event_id,
                generation: rank.generation,
                writer: write.event,
            });
        }
        if *value != write.value {
            faults.add(Fault::PresentValueDiffers { record, property });
        }
    }
    for property in last.into_keys() {
        faults.add(Fault::WrittenValueNotPresent { record, property });
    }
}
