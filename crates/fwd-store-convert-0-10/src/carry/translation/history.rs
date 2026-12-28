//! What the writes of one record must be for their outcome to be carried with them. Between two writes of one
//! generation, which do not know of each other, Ankurah decides by their events' ids, and those change.

mod arrivals;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use ankurah::proto::EventId;

pub(super) use arrivals::Arrivals;

use super::findings::cannot_carry::{CannotCarry, Refused};
use super::findings::met::{Met, Tie};
use crate::carry::c8df01cc::shapes::{Id32, Operation, PropertyId};
use crate::carry::c8df01cc::store::StoredEvent;
use crate::carry::c8df01cc::survey::{Record, Write};
use crate::carry::translation::plan::{Moved, Plan};

fn becomes_text(plan: &Plan, property: &PropertyId) -> bool {
    matches!(property, PropertyId::EntityId(id) if matches!(plan.moved.get(id), Some(Moved::ToText(_))))
}

/// Tells `met` of the ties between the writes of `record`: of those that a later write settled their number, and
/// each of the others. A write that is left out leaves nothing to tie.
pub(super) fn ties(plan: &Plan, record: &Record, arrivals: &Arrivals, met: &mut Met) {
    if record.in_line {
        return;
    }
    let mut writers: BTreeMap<PropertyId, BTreeSet<(u32, Id32)>> = BTreeMap::new();
    for Write { property, generation, event, .. } in &record.writes {
        if !becomes_text(plan, property) && !arrivals.leave_out(property, event) {
            writers.entry(*property).or_default().insert((*generation, *event));
        }
    }
    for (property, writers) in writers {
        let followed_by = |(_, event): &(u32, Id32)| {
            let before = record.before(event);
            writers.iter().map(|(_, event)| *event).filter(move |event| before.contains(event))
        };
        let followed: HashSet<Id32> = writers.iter().flat_map(followed_by).collect();
        let (settled, last): (Vec<_>, Vec<_>) = writers.into_iter().partition(|(_, event)| followed.contains(event));
        let of_one_generation = settled.chunk_by(|(first, _), (second, _)| first == second);
        met.settled_ties += of_one_generation.filter(|events| events.len() > 1).count();
        if last.len() > 1 {
            let stands = record.present[&property].rank.event_id;
            met.ties.push(Tie { record: record.id, property, between: last, stands });
        }
    }
}

/// Ankurah ranks the writes of a property by generation and then by event id, in both formats. So where the
/// greatest generation of a tie has several events, the new ids can put another one over the one that stands.
pub(super) fn turned(tie: &Tie, new_ids: &HashMap<Id32, EventId>) -> Option<Refused> {
    let new = |(generation, event): &(u32, Id32)| Some((*generation, new_ids.get(event)?, *event));
    // An event without a new id is refused itself.
    let new: Vec<_> = tie.between.iter().map(new).collect::<Option<_>>()?;
    let (.., over) = new.into_iter().max().expect("a tie is between several");
    let refusal = CannotCarry::ValueTurns { property: tie.property, stands: tie.stands, over };
    (over != tie.stands).then_some(Refused { record: tie.record, event: None, refusal })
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
    // Worked out once: asked of each write anew, it would cost the square of a long history.
    let changing_a_text: HashSet<Id32> =
        record.events.iter().filter(|event| changes_a_text(event)).map(|event| event.id).collect();
    let mut refused = Vec::new();
    let mut refuse = |event, refusal| refused.push(Refused { record: record.id, event: Some(event), refusal });
    for (event, times) in &setting {
        if *times > 1 {
            refuse(*event, CannotCarry::StringSetTwice);
        }
        if changing_a_text.contains(event) {
            refuse(*event, CannotCarry::StringBesideText);
        }
    }
    for pair in setting.windows(2) {
        let ((earlier, _), (later, _)) = (pair[0], pair[1]);
        if !record.before(&later).contains(&earlier) {
            refuse(later, CannotCarry::StringsOnTwoBranches(earlier));
        }
    }
    refused
}

fn changes_a_text(event: &StoredEvent) -> bool {
    let mut operations = event.body.operations().iter();
    operations.any(|operation| matches!(operation, Operation::Backend { backend, .. } if backend == "yrs"))
}
