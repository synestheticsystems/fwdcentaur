//! What each event does, one pair at a time: the new event has the old one's operations in their order,
//! each with its ids replaced, and nothing else.

use std::collections::{BTreeMap, BTreeSet};

use super::descriptions::Descriptions;
use super::messages::Messages;
use super::values::ValueRules;
use crate::comparison::pairing::Pairing;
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
    /// The entries that no old one gives, which stand beside one that has moved.
    beside: Entries,
    /// The properties that have become nothing.
    without_key: Vec<Property>,
}

impl ExpectedEntries<'_> {
    fn is_empty(&self) -> bool {
        self.by_key.is_empty() && self.without_key.is_empty()
    }
}

pub fn check(
    old: &Store,
    new: &Store,
    pairing: &Pairing,
    translation: &Translation<'_>,
    (descriptions, messages): (&Descriptions, &Messages),
    values: &mut ValueRules<'_>,
    findings: &mut Findings,
) {
    let mut events = EventCheck { old, new, translation, descriptions, messages, values, findings };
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
    messages: &'a Messages,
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
            Expected::Membership(component) => {
                added.insert(*component).then_some(OperationKind::Memberships(vec![*component]))
            }
            Expected::Changes(_) => Some(OperationKind::Changes),
            Expected::Edits(_) | Expected::Description => Some(OperationKind::Edits),
        });
        let expected = kinds(once);
        let found = kinds(found.iter().map(|operation| match operation {
            Operation::Membership(component) => OperationKind::Memberships(vec![Some(*component)]),
            Operation::Changes(_) => OperationKind::Changes,
            Operation::Edits(_) => OperationKind::Edits,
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

    fn expected<'a>(&mut self, event: &'a Event) -> Vec<Expected<'a>> {
        let mut expected = Vec::with_capacity(event.operations.len());
        for operation in &event.operations {
            match operation {
                Operation::Membership(component) => {
                    expected.push(Expected::Membership(self.translation.component(*component)));
                    let brought = self.translation.brought_by(*component);
                    expected.extend(brought.map(Expected::Membership));
                }
                Operation::Changes(changes) => {
                    let mut kept = Vec::with_capacity(changes.len());
                    for entries in changes {
                        let expected = self.expected_entries(event, entries);
                        if entries.is_empty() || !expected.is_empty() {
                            kept.push(expected);
                        }
                    }
                    if !kept.is_empty() {
                        expected.push(Expected::Changes(kept));
                    }
                    let describes = changes.iter().flatten().any(|(property, _)| self.descriptions.is(*property));
                    if describes && self.descriptions.step(event.id).is_some_and(|step| step.edits) {
                        expected.push(Expected::Description);
                    }
                }
                Operation::Edits(edits) => expected.push(Expected::Edits(edits)),
            }
        }
        expected.extend(self.messages.entered_with(event.id).map(Expected::Membership));
        expected
    }

    fn expected_entries<'a>(&mut self, event: &Event, entries: &'a Entries) -> ExpectedEntries<'a> {
        let mut expected = ExpectedEntries { by_key: BTreeMap::new(), beside: Entries::new(), without_key: Vec::new() };
        for (property, value) in entries.iter().filter(|(property, _)| !self.descriptions.is(**property)) {
            if self.messages.leaves_out(event.id, *property, value.as_ref()) {
                let name = self.old.catalog.name_of(*property);
                self.findings.count(format!("cleared entries that said a message had none, left out: {name}"), 1);
                continue;
            }
            expected.beside.extend(self.messages.beside(*property, value.as_ref()));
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
        for (key, value) in &expected.beside {
            let check = match found.get(key) {
                Some(found) if found == value => continue,
                Some(_) => Check::ValueDiffers,
                None => Check::EntryMissing,
            };
            self.findings.between_named(check, pair, self.new.catalog.name_of(*key));
        }
        let is_expected = |key: &Property| expected.by_key.contains_key(key) || expected.beside.contains_key(key);
        for key in found.keys().filter(|key| !is_expected(key)) {
            self.findings.between_named(Check::EntryAdded, pair, self.new.catalog.name_of(*key));
        }
    }

    fn check_edits(&mut self, pair: Pair, expected: &[TextChange], found: &[TextChange]) {
        if expected.len() != found.len() {
            self.findings.between(Check::OperationsDiffer, pair);
        }
        for (expected, found) in expected.iter().zip(found) {
            match expected.edit.with_keys(|key| self.translation.definition(key)) {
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
enum OperationKind {
    Memberships(Vec<Option<Component>>),
    Changes,
    Edits,
}

fn kinds(operations: impl Iterator<Item = OperationKind>) -> Vec<OperationKind> {
    let mut kinds: Vec<OperationKind> = Vec::new();
    for operation in operations {
        match (kinds.last_mut(), operation) {
            (Some(OperationKind::Memberships(together)), OperationKind::Memberships(more)) => together.extend(more),
            (_, operation) => kinds.push(operation),
        }
    }
    for kind in &mut kinds {
        if let OperationKind::Memberships(together) = kind {
            together.sort_unstable();
        }
    }
    kinds
}

/// Every membership of an event, wherever it stands in it.
fn memberships(kinds: &[OperationKind]) -> Vec<Option<Component>> {
    let all =
        kinds
            .iter()
            .filter_map(|kind| if let OperationKind::Memberships(together) = kind { Some(together) } else { None });
    let mut all: Vec<_> = all.flatten().copied().collect();
    all.sort_unstable();
    all
}

#[cfg(test)]
mod tests;
