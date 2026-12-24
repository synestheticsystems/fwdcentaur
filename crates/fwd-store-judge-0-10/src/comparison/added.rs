//! What a finished store holds that no old record became: the Commons' definitions, the definition of the mark
//! by which what fwd's own programs added is told, a former id for every record that has another id now, and for
//! every task that was on hold the comment that gives the reason, with the event that puts the task on hold.
//! Every one of them is worked out from the old store, and the new one must hold just these.

use std::collections::BTreeSet;

use super::pairing::Pairing;
use crate::definitions::{minted_ids, own_component, own_property, Table, Translation};
use crate::findings::{Check, Findings, Side};
use crate::store::{Component, Entries, Event, Id, Operation, Property, Record, Store, TextChange, Texts, Value};

mod former_ids;
mod holds;
mod mark;

pub use holds::{Holds, ON_HOLD};

/// How far the new store was carried over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Every record that must be is carried, and nothing is added yet but the Commons' definitions.
    Carried,
    /// All that a data folder's store holds is there.
    Finished,
}

/// The records of the new store that no old one became.
type Added<'a> = Vec<(Id, &'a Record)>;

/// Checks everything that was added. Gives the time that every added event bears but for the comments of holds
/// and the Commons' definitions, which is that of the old store's latest event.
pub fn check(
    stage: Stage,
    (old, new): (&Store, &Store),
    pairing: &Pairing,
    translation: &Translation<'_>,
    table: &Table,
    holds: &Holds<'_>,
    findings: &mut Findings,
) -> Option<u64> {
    let minted = minted_ids(table);
    let (minted, added): (Added<'_>, Added<'_>) = new
        .records
        .iter()
        .filter(|(id, _)| !pairing.has_new_record(**id))
        .map(|(id, record)| (*id, record))
        .partition(|(id, _)| minted.contains(id));
    findings.count("new records without a partner: definitions of the Commons' mint", minted.len() as u64);
    for (id, record) in minted.iter().chain(&added) {
        if record.events.len() != 1 {
            findings.in_store(Check::AddedRecordWithSecondEvent, Side::New, Some(*id), None);
        }
    }
    check_added_events(new, pairing, holds, findings);
    if stage == Stage::Carried {
        for (id, _) in added {
            findings.in_store(Check::NewRecordWithoutPartner, Side::New, Some(id), None);
        }
        return None;
    }
    let time = old.events.iter().map(|event| event.timestamp).max()?;
    let rules = Rules { old, new, pairing, translation, time };
    let (mark, added) = mark::check(&rules, added, findings);
    let former_id = rules.component("formerid");
    let (former_ids, added): (Added<'_>, Added<'_>) = added
        .into_iter()
        .partition(|(_, record)| record.components.iter().any(|component| former_id == Some(*component)));
    former_ids::check(&rules, &former_ids, findings);
    let added = holds::check(&rules, holds, &mark, added, findings);
    for (id, _) in added {
        findings.in_store(Check::NewRecordWithoutPartner, Side::New, Some(id), None);
    }
    Some(time)
}

/// Whether a carried record has no event beside its old ones' partners, but for a task that was put on hold.
fn check_added_events(new: &Store, pairing: &Pairing, holds: &Holds<'_>, findings: &mut Findings) {
    for (old, partner) in &pairing.records {
        for event in pairing.added_events(new, *partner).skip(usize::from(holds.puts_on_hold(*old))) {
            findings.in_store(Check::NewEventWithoutPartner, Side::New, Some(event.id), None);
        }
    }
}

/// What the rules for each kind of added record go by.
struct Rules<'a> {
    old: &'a Store,
    new: &'a Store,
    pairing: &'a Pairing,
    translation: &'a Translation<'a>,
    time: u64,
}

/// What an added record must be: the memberships, the values and the text that its creation event gives it.
struct Making {
    time: u64,
    components: BTreeSet<Component>,
    entries: Entries,
    text: (Id, String),
}

impl Rules<'_> {
    /// What fwd's own component has become.
    fn component(&self, label: &str) -> Option<Component> {
        self.translation.component(Component::Defined(own_component(self.old, label)?))
    }

    /// What a property of fwd's own has become, one that moved among them.
    fn property(&self, label: &str, name: &str) -> Option<Property> {
        self.translation.property(own_property(self.old, label, name)?)
    }

    fn text_key(&self, label: &str, name: &str) -> Option<Id> {
        match self.property(label, name)? {
            Property::Defined(id) => Some(id),
            Property::BuiltIn(_) => None,
        }
    }

    /// Checks the creation event of an added record against what it must be.
    fn check_making(&self, id: Id, record: &Record, making: &Making, findings: &mut Findings) {
        let Some(event) = self.new.creation_of(record) else { return };
        if event.timestamp != making.time {
            findings.in_store(Check::AddedAtAnotherTime, Side::New, Some(event.id), None);
        }
        let Some((entries, edit)) = made_in(event, &making.components) else {
            return findings.in_store(Check::AddedRecordNotOfItsShape, Side::New, Some(id), None);
        };
        let properties: BTreeSet<&Property> = entries.keys().chain(making.entries.keys()).collect();
        let mut differ: Vec<Property> = properties
            .into_iter()
            .filter(|property| entries.get(property) != making.entries.get(property))
            .copied()
            .collect();
        let (key, text) = &making.text;
        let mut written = Texts::of_state(&edit.bytes).and_then(|texts| texts.read()).unwrap_or_default();
        // A text that nothing was written to is not there, and says what an empty one says.
        if written.remove(key).unwrap_or_default() != *text || !written.is_empty() {
            differ.push(Property::Defined(*key));
        }
        for property in differ {
            let name = self.new.catalog.name_of(property);
            findings.in_store(Check::AddedValueDiffers, Side::New, Some(id), Some(name));
        }
    }
}

/// The one change of values and the one edit of a text that a record is made with, where the event has these, in
/// this order, and after them a membership in each of `components` and in no other.
fn made_in<'a>(event: &'a Event, components: &BTreeSet<Component>) -> Option<(&'a Entries, &'a TextChange)> {
    let [Operation::Changes(changes), Operation::Edits(edits), memberships @ ..] = &event.operations[..] else {
        return None;
    };
    let ([entries], [edit]) = (&changes[..], &edits[..]) else { return None };
    let added: BTreeSet<Component> = event.memberships().collect();
    // As many operations as components: each is a membership, and none is there twice.
    (added == *components && memberships.len() == components.len()).then_some((entries, edit))
}

fn text(text: &str) -> Option<Value> {
    Some(Value::Text(text.to_owned()))
}

#[cfg(test)]
mod tests;
