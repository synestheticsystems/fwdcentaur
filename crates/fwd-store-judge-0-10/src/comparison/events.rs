//! What each event does, one pair at a time: the new event has the old one's operations in their order,
//! each with its ids replaced, and nothing else.

use std::collections::{BTreeMap, BTreeSet};

use super::descriptions::Descriptions;
use super::pairing::Pairing;
use super::values::ValueRules;
use crate::definitions::Translation;
use crate::findings::{Check, Findings, Pair};
use crate::store::{Component, Entries, Event, Operation, Property, Store, TextChange, Value};

/// What an operation of the old event must have become.
enum Expected<'a> {
    /// `None` for a component that has become nothing.
    Membership(Option<Component>),
    Changes(Vec<ExpectedEntries<'a>>),
    Edits(&'a [TextChange]),
    /// One edit, of the intention's description alone.
    Description,
}

/// The entries of one change that stay in it: each old one by the key it must stand under.
struct ExpectedEntries<'a> {
    by_key: BTreeMap<Property, (Property, Option<&'a Value>)>,
    /// The properties that have become nothing.
    without_key: Vec<Property>,
}

pub fn check(
    old: &Store,
    new: &Store,
    pairing: &Pairing,
    translation: &Translation<'_>,
    descriptions: &Descriptions,
    values: &mut ValueRules<'_>,
    findings: &mut Findings,
) {
    let mut events = EventCheck { old, new, translation, descriptions, values, findings };
    for (event, partner) in pairing.of_events(old, new) {
        if !descriptions.is_unruled(event.id) {
            events.check(event, partner);
        }
    }
}

struct EventCheck<'a, 'v> {
    old: &'a Store,
    new: &'a Store,
    translation: &'a Translation<'a>,
    descriptions: &'a Descriptions,
    values: &'a mut ValueRules<'v>,
    findings: &'a mut Findings,
}

impl EventCheck<'_, '_> {
    fn check(&mut self, event: &Event, partner: &Event) {
        let pair = Pair { old: event.id, new: partner.id };
        let expected = self.expected(event);
        if expected.is_empty() {
            self.findings.between(Check::EventLeftWithNothing, pair);
        }
        self.check_order(pair, &expected, &partner.operations);
        // One operation too many or too few says nothing of the others, so the batches of each kind are
        // still compared in their order.
        let changes = expected.iter().filter_map(|expected| match expected {
            Expected::Changes(changes) => Some(changes),
            _ => None,
        });
        let new_changes = partner.operations.iter().filter_map(|operation| match operation {
            Operation::Changes(changes) => Some(changes),
            _ => None,
        });
        for (changes, new_changes) in changes.zip(new_changes) {
            if changes.len() != new_changes.len() {
                self.findings.between(Check::OperationsDiffer, pair);
            }
            for (entries, new_entries) in changes.iter().zip(new_changes) {
                self.check_entries(event, pair, entries, new_entries);
            }
        }
        let edits = expected.iter().filter(|expected| matches!(expected, Expected::Edits(_) | Expected::Description));
        let new_edits = partner.operations.iter().filter_map(|operation| match operation {
            Operation::Edits(edits) => Some(edits),
            _ => None,
        });
        for (expected, new_edits) in edits.zip(new_edits) {
            match expected {
                Expected::Edits(edits) => self.check_edits(pair, edits, new_edits),
                _ => self.check_description(pair, new_edits),
            }
        }
    }

    /// The memberships that an event adds between two of its batches are a set: Ankurah writes them in the order
    /// of the components' ids, and no reader goes by it. Every other operation has its place.
    fn check_order(&mut self, pair: Pair, expected: &[Expected<'_>], found: &[Operation]) {
        let mut added = BTreeSet::new();
        // Two components can bring one and the same, which the record comes to be in once.
        let once = expected.iter().filter_map(|expected| match expected {
            Expected::Membership(component) => added.insert(*component).then_some(Step::Memberships(vec![*component])),
            Expected::Changes(_) => Some(Step::Changes),
            Expected::Edits(_) | Expected::Description => Some(Step::Edits),
        });
        let expected = steps(once);
        let found = steps(found.iter().map(|operation| match operation {
            Operation::Membership(component) => Step::Memberships(vec![Some(*component)]),
            Operation::Changes(_) => Step::Changes,
            Operation::Edits(_) => Step::Edits,
        }));
        if memberships(&expected) != memberships(&found) {
            self.findings.between(Check::MembershipsDiffer, pair);
            if !expected.iter().map(std::mem::discriminant).eq(found.iter().map(std::mem::discriminant)) {
                self.findings.between(Check::OperationsDiffer, pair);
            }
        } else if expected != found {
            self.findings.between(Check::OperationsDiffer, pair);
        }
    }

    fn expected<'a>(&self, event: &'a Event) -> Vec<Expected<'a>> {
        let mut expected = Vec::with_capacity(event.operations.len());
        for operation in &event.operations {
            match operation {
                Operation::Membership(component) => {
                    expected.push(Expected::Membership(self.translation.component(*component)));
                    let brought = self.translation.brought_by(*component);
                    expected.extend(brought.map(|component| Expected::Membership(Some(component))));
                }
                Operation::Changes(changes) => {
                    let left = changes.iter().filter(|entries| {
                        entries.is_empty() || entries.keys().any(|property| !self.descriptions.is(*property))
                    });
                    let left: Vec<_> = left.map(|entries| self.expected_entries(entries)).collect();
                    if !left.is_empty() {
                        expected.push(Expected::Changes(left));
                    }
                    let describes = changes.iter().flatten().any(|(property, _)| self.descriptions.is(*property));
                    if describes && self.descriptions.step(event.id).is_some_and(|step| step.edits) {
                        expected.push(Expected::Description);
                    }
                }
                Operation::Edits(edits) => expected.push(Expected::Edits(edits)),
            }
        }
        expected
    }

    fn expected_entries<'a>(&self, entries: &'a Entries) -> ExpectedEntries<'a> {
        let mut expected = ExpectedEntries { by_key: BTreeMap::new(), without_key: Vec::new() };
        for (property, value) in entries.iter().filter(|(property, _)| !self.descriptions.is(**property)) {
            match self.translation.property(*property) {
                // Two old properties under one new key leave one of them without a place.
                Some(key) if !expected.by_key.contains_key(&key) => {
                    expected.by_key.insert(key, (*property, value.as_ref()));
                }
                _ => expected.without_key.push(*property),
            }
        }
        expected
    }

    fn check_entries(&mut self, event: &Event, pair: Pair, expected: &ExpectedEntries<'_>, found: &Entries) {
        for property in &expected.without_key {
            let name = self.old.catalog.name_of(*property);
            self.findings.between_named(Check::EntryMissing, pair, name);
        }
        for (key, (property, value)) in &expected.by_key {
            match found.get(key) {
                Some(found) => {
                    self.values.check_entry(event, pair, *property, *value, found.as_ref(), self.findings);
                }
                None => {
                    let name = self.old.catalog.name_of(*property);
                    self.findings.between_named(Check::EntryMissing, pair, name);
                }
            }
        }
        for key in found.keys().filter(|key| !expected.by_key.contains_key(key)) {
            self.findings.between_named(Check::EntryAdded, pair, self.new.catalog.name_of(*key));
        }
    }

    fn check_edits(&mut self, pair: Pair, expected: &[TextChange], found: &[TextChange]) {
        if expected.len() != found.len() {
            self.findings.between(Check::OperationsDiffer, pair);
        }
        for (expected, found) in expected.iter().zip(found) {
            match expected.edit.with_keys(|key| self.translation.text_key(key)) {
                Ok(edit) if edit == found.edit => self.findings.count("edits of texts compared", 1),
                Ok(_) => self.findings.between(Check::TextEditDiffers, pair),
                Err(key) => {
                    let name = self.old.catalog.name_of(Property::Defined(key));
                    self.findings.between_named(Check::TextEditDiffers, pair, name);
                }
            }
        }
    }

    /// The edit of a description is one change that names no other text. What it writes is read where the
    /// edits are made again.
    fn check_description(&mut self, pair: Pair, found: &[TextChange]) {
        let [change] = found else {
            return self.findings.between(Check::OperationsDiffer, pair);
        };
        if change.edit.keys().iter().any(|key| *key != self.descriptions.text_key()) {
            self.findings.between(Check::TextEditDiffers, pair);
        }
    }
}

/// An operation by its kind, and the memberships that stand next to one another as one, in the order of the
/// components.
#[derive(PartialEq)]
enum Step {
    Memberships(Vec<Option<Component>>),
    Changes,
    Edits,
}

fn steps(operations: impl Iterator<Item = Step>) -> Vec<Step> {
    let mut steps: Vec<Step> = Vec::new();
    for operation in operations {
        match (steps.last_mut(), operation) {
            (Some(Step::Memberships(together)), Step::Memberships(more)) => together.extend(more),
            (_, operation) => steps.push(operation),
        }
    }
    for step in &mut steps {
        if let Step::Memberships(together) = step {
            together.sort_unstable();
        }
    }
    steps
}

/// Every membership of an event, wherever it stands in it.
fn memberships(steps: &[Step]) -> Vec<Option<Component>> {
    let all =
        steps.iter().filter_map(|step| if let Step::Memberships(together) = step { Some(together) } else { None });
    let mut all: Vec<_> = all.flatten().copied().collect();
    all.sort_unstable();
    all
}

#[cfg(test)]
mod tests;
