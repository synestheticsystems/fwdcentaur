//! What a value of the old store must be in the new: the same, with every id of a record that it holds
//! replaced by the partner's. The rules hold for a value an event sets and for one that stands at present.

use std::collections::BTreeMap;

use serde_json::Value as Json;

use crate::definitions::{own_property, Translation};
use crate::findings::{Check, Findings, Pair};
use crate::raw_bytes::json_text;
use crate::store::{Event, Id, Property, Store, Value};

mod anchor_keys;
mod json;

use anchor_keys::AnchorProperties;
use json::each_string;
pub use json::JsonIds;

/// A reference to a record that the old store does not hold, which is carried as it stands.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct AbsentReference {
    /// The event that sets it.
    pub old_event: Id,
    pub new_event: Id,
    pub property: String,
    /// Whether a former id of the old store says which record had that id.
    pub known_by_a_former_id: bool,
}

pub struct ValueRules<'a> {
    old: &'a Store,
    new: &'a Store,
    translation: &'a Translation<'a>,
    json: JsonIds<'a>,
    /// Properties of fwd's own whose values have a rule of their own, where the old catalog has them.
    serves: Option<Property>,
    hold: Option<Property>,
    anchor: Option<AnchorProperties>,
    old_former_ids: BTreeMap<String, Vec<Id>>,
    new_former_ids: BTreeMap<String, Vec<Id>>,
    absent: Vec<AbsentReference>,
}

impl<'a> ValueRules<'a> {
    pub fn new(old: &'a Store, new: &'a Store, translation: &'a Translation<'a>) -> Self {
        Self {
            old,
            new,
            translation,
            json: JsonIds::new(old, translation.partners()),
            serves: own_property(old, "principal", "serves"),
            hold: own_property(old, "task", "hold"),
            anchor: AnchorProperties::of(old),
            old_former_ids: former_ids(old),
            new_former_ids: former_ids(new),
            absent: Vec::new(),
        }
    }

    /// Checks an entry of an old event against the one that stands for it, and counts what it holds.
    pub fn check_entry(
        &mut self,
        event: &Event,
        pair: Pair,
        property: Property,
        old: Option<&Value>,
        new: Option<&Value>,
        findings: &mut Findings,
    ) {
        findings.count("entries of last-writer-wins changes compared", 1);
        if self.hold == Some(property) {
            findings.count("entries under a task's hold", 1);
        }
        match old {
            Some(Value::Reference(id)) if !self.old.records.contains_key(id) => {
                self.check_absent_reference(pair, property, *id, findings);
            }
            Some(Value::Json(json)) => self.count_strings_like_ids(property, json, findings),
            _ => {}
        }
        self.check(event, pair, property, old, new, findings);
    }

    /// Checks one value against the one that stands for it. `event` is the old event that set it.
    pub fn check(
        &self,
        event: &Event,
        pair: Pair,
        property: Property,
        old: Option<&Value>,
        new: Option<&Value>,
        findings: &mut Findings,
    ) {
        let (Some(old), Some(new)) = (old, new) else {
            if old.is_some() || new.is_some() {
                self.differs(Check::ValueDiffers, pair, property, findings);
            }
            // The id of a record that is not carried is a fault whatever the new store has in its place.
            if let Some(old) = old {
                self.check_names_carried_records(old, pair, property, findings);
            }
            return;
        };
        match (old, new) {
            (Value::Reference(id), _) => self.check_reference(pair, property, *id, new, findings),
            (Value::Json(old), Value::Json(new)) => self.check_json(pair, property, old, new, findings),
            (Value::Json(_), _) => {
                self.check_names_carried_records(old, pair, property, findings);
                self.differs(Check::ValueDiffers, pair, property, findings);
            }
            (Value::Text(text), _) if self.serves == Some(property) => {
                self.check_serves(pair, property, text, new, findings);
            }
            (Value::Text(key), _) if self.anchor.as_ref().is_some_and(|anchor| anchor.key == property) => {
                self.check_anchor_key(event, pair, property, key, new, findings);
            }
            _ if old != new => self.differs(Check::ValueDiffers, pair, property, findings),
            _ => {}
        }
    }

    /// The references to absent records, in the order of the events that set them.
    pub fn finish(mut self, findings: &mut Findings) -> Vec<AbsentReference> {
        self.absent.sort();
        findings.count("references to records that the old store does not hold", self.absent.len() as u64);
        self.absent
    }

    fn differs(&self, check: Check, pair: Pair, property: Property, findings: &mut Findings) {
        findings.between_named(check, pair, self.old.catalog.name_of(property));
    }

    /// The id that a record is named by now: its partner's, or its own where the old store does not hold it. `None`
    /// for a record that is not carried.
    fn record_now(&self, id: Id) -> Option<Id> {
        if self.old.records.contains_key(&id) {
            self.translation.record(id)
        } else {
            Some(id)
        }
    }

    fn check_reference(&self, pair: Pair, property: Property, id: Id, new: &Value, findings: &mut Findings) {
        let expected = match property {
            // The catalog's own references are to definitions, which can stand elsewhere now and have no partner.
            Property::BuiltIn(_) if self.old.records.contains_key(&id) => self.translation.definition(id),
            _ => self.record_now(id),
        };
        let Some(expected) = expected else {
            return self.differs(Check::NamesARecordNotCarried, pair, property, findings);
        };
        // The table gives a minted definition its id whether or not the new store has it, and what a carried one names
        // must be there. The finding is of the definition that is not, and names the property that leads to it.
        if self.old.records.contains_key(&id) && !self.new.records.contains_key(&expected) {
            self.differs(Check::DefinitionMissing, Pair { old: id, new: expected }, property, findings);
        }
        if *new != Value::Reference(expected) {
            self.differs(Check::ReferenceDiffers, pair, property, findings);
        }
    }

    /// A reference to a record that is not there stays as it is. Where a former id knows which record had
    /// the id, the new store's former id must lead to that record's partner.
    fn check_absent_reference(&mut self, pair: Pair, property: Property, id: Id, findings: &mut Findings) {
        let text = id.to_string();
        let before = self.old_former_ids.get(&text).map(Vec::as_slice).unwrap_or_default();
        let now = self.new_former_ids.get(&text).map(Vec::as_slice).unwrap_or_default();
        if !before.is_empty() {
            let mut partners: Vec<Option<Id>> = before.iter().map(|record| self.translation.record(*record)).collect();
            let mut now: Vec<Option<Id>> = now.iter().copied().map(Some).collect();
            partners.sort_unstable();
            now.sort_unstable();
            if partners != now {
                self.differs(Check::FormerIdLeadsElsewhere, pair, property, findings);
            }
        }
        self.absent.push(AbsentReference {
            old_event: pair.old,
            new_event: pair.new,
            property: self.old.catalog.name_of(property),
            known_by_a_former_id: !before.is_empty(),
        });
    }

    fn check_json(&self, pair: Pair, property: Property, old: &Json, new: &Json, findings: &mut Findings) {
        for check in self.json.faults(old, Some(new)) {
            self.differs(check, pair, property, findings);
        }
    }

    /// The scopes that a principal answers for stand as JSON in a string. One that is no JSON, or gives a key twice, is
    /// the same string.
    fn check_serves(&self, pair: Pair, property: Property, old: &str, new: &Value, findings: &mut Findings) {
        let parsed = json_text::read(old.as_bytes()).ok().filter(|json| self.json.holds_an_old_id(json));
        let Some(parsed) = parsed else {
            if new.as_text() != Some(old) {
                self.differs(Check::ValueDiffers, pair, property, findings);
            }
            return;
        };
        match new.as_text().and_then(|new| json_text::read(new.as_bytes()).ok()) {
            Some(new) => self.check_json(pair, property, &parsed, &new, findings),
            None => self.differs(Check::ValueDiffers, pair, property, findings),
        }
    }

    /// An anchor's key is a hash over its repository's id, so it is another now wherever that id is. Both keys are
    /// worked out from the anchor's own values as they stand after the event that sets the key.
    fn check_anchor_key(
        &self,
        event: &Event,
        pair: Pair,
        property: Property,
        old: &str,
        new: &Value,
        findings: &mut Findings,
    ) {
        let anchor = self.anchor.as_ref().and_then(|properties| properties.after(self.old, event));
        let keys = anchor.and_then(|anchor| {
            let repository = self.record_now(anchor.repository)?;
            Some((anchor.key_in(anchor.repository), anchor.key_in(repository)))
        });
        match keys {
            Some((key, key_now)) if key == old && new.as_text() == Some(&key_now) => {}
            _ => self.differs(Check::AnchorKeyNotOfItsAnchor, pair, property, findings),
        }
    }

    fn check_names_carried_records(&self, old: &Value, pair: Pair, property: Property, findings: &mut Findings) {
        let is_not_carried = |id| self.old.records.contains_key(&id) && self.translation.record(id).is_none();
        let faults = match (property, old) {
            (Property::Defined(_), Value::Reference(id)) if is_not_carried(*id) => vec![Check::NamesARecordNotCarried],
            (_, Value::Json(json)) => self.json.faults(json, None),
            _ => Vec::new(),
        };
        for check in faults.into_iter().filter(|check| *check == Check::NamesARecordNotCarried) {
            self.differs(check, pair, property, findings);
        }
    }

    fn count_strings_like_ids(&self, property: Property, json: &Json, findings: &mut Findings) {
        let mut strangers = 0;
        each_string(json, &mut |text| {
            strangers += u64::from(Id::shapes(text) && self.json.old_record(text).is_none());
        });
        if strangers > 0 {
            let property = self.old.catalog.name_of(property);
            findings.count(format!("strings of an id's shape that name no old record: {property}"), strangers);
        }
    }
}

/// Each earlier id that a former id of the store holds, with the records it leads to. In the new store,
/// where no definition says what it was made in, fwd's component is the only one of its label.
fn former_ids(store: &Store) -> BTreeMap<String, Vec<Id>> {
    let mut leads: BTreeMap<String, Vec<Id>> = BTreeMap::new();
    let properties = store.catalog.labelled("formerid").next().and_then(|component| {
        let former = store.catalog.property_of(component, "former")?;
        let record = Property::Defined(store.catalog.property_of(component, "record")?);
        Some((former, record))
    });
    let Some((former, names)) = properties else { return leads };
    for record in store.records.values() {
        let text = record.state.as_ref().and_then(|state| state.texts.get(&former));
        if let (Some(text), Some(leads_to)) = (text, record.value(names).and_then(Value::as_reference)) {
            leads.entry(text.clone()).or_default().push(leads_to);
        }
    }
    leads
}

#[cfg(test)]
mod tests;
