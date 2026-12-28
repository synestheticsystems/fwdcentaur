//! What a record holds at present: the new record is in the components the old one's have become, at the
//! head that the old one stood at, with every value and every text of the old one and no other.

use std::collections::{BTreeMap, BTreeSet};

use super::descriptions::Descriptions;
use super::messages::Messages;
use super::values::ValueRules;
use crate::comparison::added::{Holds, ON_HOLD};
use crate::comparison::pairing::Pairing;
use crate::definitions::Translation;
use crate::findings::{Check, Findings, Pair};
use crate::store::{Component, Id, Property, Record, State, Store, Value, Written};

pub fn check(
    old: &Store,
    new: &Store,
    pairing: &Pairing,
    translation: &Translation<'_>,
    (descriptions, messages, holds): (&Descriptions, &Messages, &Holds<'_>),
    values: &ValueRules<'_>,
    findings: &mut Findings,
) {
    let mut present = PresentCheck { old, new, pairing, translation, descriptions, messages, values, findings };
    for (id, partner) in &pairing.records {
        let (record, new_record) = (&old.records[id], &new.records[partner]);
        // A record without a state is found where each store is looked at by itself.
        if let (Some(state), Some(new_state)) = (&record.state, &new_record.state) {
            let pair = Pair { old: *id, new: *partner };
            present.check_components(pair, record, new_record);
            // Where a task was put on hold, the event that did it stands last and has written the status.
            let on_hold = holds.puts_on_hold(*id).then(|| pairing.added_events(new, *partner).next()).flatten();
            let head = match on_hold {
                Some(event) => Some(vec![(event.generation(), event.id)]),
                None => pairing.clock(&state.head),
            };
            if head.as_ref() != Some(&new_state.head) {
                present.findings.between(Check::HeadsDiffer, pair);
            }
            let status = on_hold.map(|event| Written {
                value: Some(Value::Text(ON_HOLD.to_owned())),
                generation: event.generation(),
                event: event.id,
            });
            let replaces = |property| status.as_ref().filter(|_| holds.is_status(property));
            present.check_values(pair, state, new_state, replaces);
            present.check_texts(pair, state, new_state);
        }
    }
}

struct PresentCheck<'a, 'v> {
    old: &'a Store,
    new: &'a Store,
    pairing: &'a Pairing,
    translation: &'a Translation<'a>,
    descriptions: &'a Descriptions,
    messages: &'a Messages,
    values: &'a ValueRules<'v>,
    findings: &'a mut Findings,
}

impl PresentCheck<'_, '_> {
    fn check_components(&mut self, pair: Pair, old: &Record, new: &Record) {
        let mut expected: BTreeSet<Option<Component>> = BTreeSet::new();
        for component in &old.components {
            expected.insert(self.translation.component(*component));
            expected.extend(self.translation.brought_by(*component));
        }
        for event in self.old.events_of(old) {
            expected.extend(self.messages.entered_with(event.id));
        }
        if expected != new.components.iter().copied().map(Some).collect() {
            self.findings.between(Check::ComponentsDiffer, pair);
        }
    }

    /// `replaces` gives what stands in the place of an old value that an added event wrote anew.
    fn check_values<'w>(
        &mut self,
        pair: Pair,
        old: &State,
        new: &State,
        replaces: impl Fn(Property) -> Option<&'w Written>,
    ) {
        let mut unmatched: BTreeSet<Property> = new.values.keys().copied().collect();
        for (property, written) in old.values.iter().filter(|(property, _)| !self.descriptions.is(**property)) {
            if self.messages.leaves_out(written.event, *property, written.value.as_ref()) {
                continue;
            }
            if let Some((key, value)) = self.messages.beside(*property, written.value.as_ref()) {
                unmatched.remove(&key);
                self.check_beside(pair, key, value, written, new);
            }
            let key = self.translation.property(*property).filter(|key| unmatched.remove(key));
            match key.and_then(|key| new.values.get(&key)) {
                Some(new_written) if replaces(*property).is_some() => {
                    if replaces(*property) != Some(new_written) {
                        let name = self.old.catalog.name_of(*property);
                        self.findings.between_named(Check::ValueDiffers, pair, name);
                    }
                }
                Some(new_written) => self.check_value(pair, *property, written, new_written),
                None => {
                    let name = self.old.catalog.name_of(*property);
                    self.findings.between_named(Check::PresentValueMissing, pair, name);
                }
            }
        }
        for key in unmatched {
            self.findings.between_named(Check::PresentValueAdded, pair, self.new.catalog.name_of(key));
        }
    }

    /// Checks a value that no old one gives and that stands beside what `old` has become, written with it.
    fn check_beside(&mut self, pair: Pair, key: Property, value: Option<Value>, old: &Written, new: &State) {
        let check = match new.values.get(&key) {
            None => Check::PresentValueMissing,
            Some(found) if found.value != value => Check::ValueDiffers,
            Some(found) if !self.is_written_with(old, found) => Check::PresentValueByAnotherEvent,
            Some(_) => return,
        };
        self.findings.between_named(check, pair, self.new.catalog.name_of(key));
    }

    /// Whether the partner of the event that wrote `old` wrote `new`.
    fn is_written_with(&self, old: &Written, new: &Written) -> bool {
        (new.generation, Some(&new.event)) == (old.generation, self.pairing.events.get(&old.event))
    }

    fn check_value(&mut self, pair: Pair, property: Property, old: &Written, new: &Written) {
        self.findings.count("present last-writer-wins values compared", 1);
        if !self.is_written_with(old, new) {
            let name = self.old.catalog.name_of(property);
            self.findings.between_named(Check::PresentValueByAnotherEvent, pair, name);
        }
        let event = self.old.event(old.event).expect("the old store's present values are what its events give");
        self.values.check(event, pair, property, old.value.as_ref(), new.value.as_ref(), self.findings);
    }

    fn check_texts(&mut self, pair: Pair, old: &State, new: &State) {
        let mut expected: BTreeMap<Id, String> = BTreeMap::new();
        for (key, text) in &old.texts {
            // A key that has become nothing, or the one of another text, leaves the text without a place.
            let placed = self.translation.definition(*key).filter(|key| !expected.contains_key(key));
            match placed {
                Some(key) => {
                    expected.insert(key, text.clone());
                }
                None => {
                    let name = self.old.catalog.name_of(Property::Defined(*key));
                    self.findings.between_named(Check::PresentTextDiffers, pair, name);
                }
            }
        }
        let mut described = old.values.iter().filter(|(property, _)| self.descriptions.is(**property));
        let described = described
            .next()
            .map(|(_, written)| written.value.as_ref().and_then(Value::as_text).unwrap_or_default().to_owned());
        let has_description = described.is_some();
        // An empty description can be a text that is empty or one that is not there.
        if let Some(text) =
            described.filter(|text| !text.is_empty() || new.texts.contains_key(&self.descriptions.text_key()))
        {
            let key = self.descriptions.text_key();
            // A text that has this key already, as a task's `what` does, is without a place too.
            if expected.insert(key, text).is_some() {
                let name = self.new.catalog.name_of(Property::Defined(key));
                self.findings.between_named(Check::PresentTextDiffers, pair, name);
            }
        }
        let keys: BTreeSet<&Id> = expected.keys().chain(new.texts.keys()).collect();
        for key in keys {
            if expected.get(key) != new.texts.get(key) {
                let name = self.new.catalog.name_of(Property::Defined(*key));
                self.findings.between_named(Check::PresentTextDiffers, pair, name);
            }
        }
        self.findings.count("present texts compared", expected.len() as u64);
        self.check_log(pair, old, new, has_description);
    }

    /// The log of edits that the texts are kept as is the old one's. A description's is written by writers of
    /// the new store's own, and is set aside.
    fn check_log(&mut self, pair: Pair, old: &State, new: &State, has_description: bool) {
        let Ok(expected) = old.edit.with_keys(|key| self.translation.definition(key)) else {
            return; // The text under the key is found above.
        };
        let same = if has_description {
            let (carried, described) = new.edit.clone().split_by_writers_of(&expected);
            carried == expected && described.keys().iter().all(|key| *key == self.descriptions.text_key())
        } else {
            new.edit == expected
        };
        if !same {
            return self.findings.between(Check::PresentTextDiffers, pair);
        }
        if !has_description && !old.text_bytes.is_empty() {
            self.findings.count("logs of edits compared", 1);
            if self.bytes_with_new_keys(old) != new.text_bytes {
                self.findings.count("logs of edits that are equal and stand in other bytes", 1);
            }
        }
    }

    /// The old log's bytes with each key replaced where it stands. An encoding keeps the keys as text, and
    /// all are of one length.
    fn bytes_with_new_keys(&self, old: &State) -> Vec<u8> {
        let mut bytes = old.text_bytes.clone();
        for key in old.edit.keys() {
            let Some(new) = self.translation.definition(key) else { continue };
            let (key, new) = (key.to_string(), new.to_string());
            let mut at = 0;
            while let Some(found) = bytes[at..].windows(key.len()).position(|window| window == key.as_bytes()) {
                bytes[at + found..at + found + key.len()].copy_from_slice(new.as_bytes());
                at += found + key.len();
            }
        }
        bytes
    }
}

#[cfg(test)]
mod tests;
