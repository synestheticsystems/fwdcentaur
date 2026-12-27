//! An intention's description, which was a last-writer-wins value and is a collaborative text. What the
//! new events write of it cannot be held to an old edit, since there was none, so it is held to what it
//! says: after each event that set the description, the text is the string that the old event set.

use std::collections::BTreeMap;

use crate::comparison::pairing::Pairing;
use crate::definitions::{DefinitionTable, DESCRIPTION, GENERAL, INTENTION};
use crate::findings::{Check, Findings, Pair, Side};
use crate::store::{Event, Id, Property, Record, Store, TextError, Texts, Value};

/// What an old event does to its record's description.
pub struct DescriptionStep {
    /// The description after the event; empty where the event cleared it.
    pub text: String,
    /// Whether the new event has an edit for it. One that leaves an empty description empty has none.
    pub edits: bool,
}

pub struct Descriptions {
    /// The old property, where the table names one.
    old: Option<Property>,
    /// The text that has it now.
    new: Id,
    /// By the old event.
    steps: BTreeMap<Id, DescriptionStep>,
    /// The old events that set it in a way for which no rule says what they become, each with the check
    /// that it fails.
    unruled: Vec<(Id, Check)>,
}

impl Descriptions {
    pub fn of(old: &Store, table: &DefinitionTable) -> Self {
        let property = table.property(INTENTION, DESCRIPTION);
        let old_property = property.map(|line| Property::Defined(line.old_id));
        let general = GENERAL.iter().find(|general| general.name == DESCRIPTION);
        let new = general.expect("one of the general components has the descriptions").property;
        let mut descriptions = Self { old: old_property, new, steps: BTreeMap::new(), unruled: Vec::new() };
        for record in old.records.values() {
            descriptions.add_steps(old, record);
        }
        descriptions
    }

    fn add_steps(&mut self, old: &Store, record: &Record) {
        // Where no two events stand at one generation each follows all before it, and no history need be walked.
        let events = || old.events_of(record);
        let has_branches = events().zip(events().skip(1)).any(|(one, next)| one.generation() == next.generation());
        let mut before = String::new();
        let mut last_set = None;
        for event in events() {
            let set: Vec<&Option<Value>> =
                event.entries().filter(|(property, _)| self.is(**property)).map(|(_, value)| value).collect();
            if set.is_empty() {
                continue;
            }
            // Of two values set on two branches the later one stands, where a text would merge the two edits.
            let last = last_set.replace(event.id);
            let follows = |last| !has_branches || old.history(event).any(|before| before.id == last);
            if last.is_some_and(|last| !follows(last)) {
                self.unruled.push((event.id, Check::DescriptionSetOnTwoBranches));
                continue;
            }
            match set[..] {
                [value] if event.text_changes().next().is_none() => {
                    let text = value.as_ref().and_then(Value::as_text).unwrap_or_default().to_owned();
                    self.steps.insert(
                        event.id,
                        DescriptionStep { edits: !(text.is_empty() && before.is_empty()), text: text.clone() },
                    );
                    before = text;
                }
                _ => self.unruled.push((event.id, Check::DescriptionSetTwice)),
            }
        }
    }

    /// Whether this is the property that the old store keeps descriptions under.
    pub fn is(&self, property: Property) -> bool {
        self.old == Some(property)
    }

    /// The text that descriptions stand in now.
    pub fn text_key(&self) -> Id {
        self.new
    }

    pub fn step(&self, event: Id) -> Option<&DescriptionStep> {
        self.steps.get(&event)
    }

    pub fn is_unruled(&self, event: Id) -> bool {
        self.unruled.iter().any(|(unruled, _)| *unruled == event)
    }

    /// Makes the new records' edits again and reads each description after each event that set it.
    pub fn check(&self, old: &Store, new: &Store, pairing: &Pairing, findings: &mut Findings) {
        for (event, check) in &self.unruled {
            findings.in_store(*check, Side::Old, Some(*event), None);
        }
        for record in old.records.values() {
            if !old.events_of(record).any(|event| self.steps.contains_key(&event.id)) {
                continue;
            }
            let texts = Texts::new();
            let mut before = BTreeMap::new();
            for event in old.events_of(record) {
                let partner = pairing.events.get(&event.id).and_then(|partner| new.event(*partner));
                // An event without a partner is found by itself, and the texts go on without it.
                let Some(partner) = partner else { continue };
                let after = apply(&texts, partner).ok();
                if let Some(step) = self.steps.get(&event.id) {
                    let pair = Pair { old: event.id, new: partner.id };
                    let mut others = after.clone().unwrap_or_default();
                    // A text that nothing was written to is not there, and says what an empty one says.
                    let description = others.remove(&self.new).unwrap_or_default();
                    before.remove(&self.new);
                    if after.is_none() || description != step.text {
                        findings.between(Check::DescriptionDiffers, pair);
                    }
                    if others != before {
                        findings.between(Check::TextEditDiffers, pair);
                    }
                    findings.count("descriptions compared after the event that set them", 1);
                }
                before = after.unwrap_or_default();
            }
        }
    }
}

/// Every text of the record once the event's edits are made.
fn apply(texts: &Texts, event: &Event) -> Result<BTreeMap<Id, String>, TextError> {
    for change in event.text_changes() {
        texts.apply(&change.bytes)?;
    }
    texts.read()
}

#[cfg(test)]
mod tests;
