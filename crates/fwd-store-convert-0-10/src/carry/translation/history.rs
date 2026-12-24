//! What the writes of one record must be for their outcome to be carried with them. Between two writes
//! that do not know of each other Ankurah decides by their events' ids, and those change.

mod arrivals;

use std::collections::{BTreeMap, BTreeSet};

pub(super) use arrivals::Arrivals;

use super::met::Met;
use super::refusal::{Refusal, Refused};
use crate::carry::c8df01cc::shapes::{Id32, Operation, PropertyId};
use crate::carry::c8df01cc::survey::{Record, Write};
use crate::carry::plan::{Moved, Plan};

fn becomes_text(plan: &Plan, property: &PropertyId) -> bool {
    matches!(property, PropertyId::EntityId(id) if matches!(plan.moved.get(id), Some(Moved::ToText(_))))
}

/// Every value `record` has must be that of the only write of its generation. An earlier generation may
/// have several: whichever stood among them, a later write settled it.
pub(super) fn decided_by_ids(plan: &Plan, record: &Record, met: &mut Met) -> Vec<Refused> {
    let mut writers: BTreeMap<PropertyId, BTreeMap<u32, BTreeSet<Id32>>> = BTreeMap::new();
    for Write { property, generation, event, .. } in &record.writes {
        if !becomes_text(plan, property) {
            writers.entry(*property).or_default().entry(*generation).or_default().insert(*event);
        }
    }
    let mut refused = Vec::new();
    for (property, mut by_generation) in writers {
        let (generation, last) = by_generation.pop_last().expect("a property that is written has a write");
        if last.len() > 1 {
            let refusal = Refusal::DecidedByIds { property, generation, count: last.len() };
            refused.push(Refused { record: record.id, event: None, refusal });
        }
        met.settled_ties += by_generation.values().filter(|events| events.len() > 1).count();
    }
    refused
}

/// A string that becomes a text is written as the change from the one before it, so each event that sets
/// one must follow the last that did: of two on different branches the later write stands as a string,
/// where a text would hold both. And no rule says how such a change stands beside another in one event.
pub(super) fn strings_that_become_text(plan: &Plan, record: &Record) -> Vec<Refused> {
    let mut setting: Vec<(Id32, usize)> = Vec::new();
    for write in record.writes.iter().filter(|write| becomes_text(plan, &write.property)) {
        match setting.last_mut() {
            Some((event, times)) if *event == write.event => *times += 1,
            _ => setting.push((write.event, 1)),
        }
    }
    let mut refused = Vec::new();
    let mut refuse = |event, refusal| refused.push(Refused { record: record.id, event: Some(event), refusal });
    for (event, times) in &setting {
        if *times > 1 {
            refuse(*event, Refusal::StringSetTwice);
        }
        if changes_a_text(record, event) {
            refuse(*event, Refusal::StringBesideText);
        }
    }
    for pair in setting.windows(2) {
        let ((earlier, _), (later, _)) = (pair[0], pair[1]);
        if !record.before(&later).contains(&earlier) {
            refuse(later, Refusal::StringsOnTwoBranches(earlier));
        }
    }
    refused
}

fn changes_a_text(record: &Record, event: &Id32) -> bool {
    let of_event = record.events.iter().filter(|stored| stored.id == *event);
    of_event
        .flat_map(|stored| stored.body.operations())
        .any(|operation| matches!(operation, Operation::Backend { backend, .. } if backend == "yrs"))
}
