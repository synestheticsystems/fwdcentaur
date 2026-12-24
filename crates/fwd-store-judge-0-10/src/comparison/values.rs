//! What a value of the old store must be in the new: the same, with every id of a record that it holds
//! replaced by the partner's. The rules hold for a value an event sets and for one that stands at present.

use std::collections::BTreeMap;

use serde_json::Value as Json;

use crate::definitions::{own_property, Translation};
use crate::findings::{Check, Findings, Pair};
use crate::store::{Event, Id, Property, Store, Value};

mod anchor_keys;

use anchor_keys::AnchorProperties;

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
    translation: &'a Translation<'a>,
    /// Properties of fwd's own whose values have a rule of their own, where the old catalog has them.
    serves: Option<Property>,
    hold: Option<Property>,
    anchor: Option<AnchorProperties>,
    old_former_ids: BTreeMap<String, Vec<Id>>,
    new_former_ids: BTreeMap<String, Vec<Id>>,
    absent: Vec<AbsentReference>,
}

impl<'a> ValueRules<'a> {
    pub fn new(old: &'a Store, new: &Store, translation: &'a Translation<'a>) -> Self {
        Self {
            old,
            translation,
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
            // The id of a record that was left is a fault whatever the new store has in its place.
            if let Some(old) = old {
                self.check_names_no_left_record(old, pair, property, findings);
            }
            return;
        };
        match (old, new) {
            (Value::Reference(id), _) => self.check_reference(pair, property, *id, new, findings),
            (Value::Json(old), Value::Json(new)) => self.check_json(pair, property, old, new, findings),
            (Value::Json(_), _) => {
                self.check_names_no_left_record(old, pair, property, findings);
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

    fn check_reference(&self, pair: Pair, property: Property, id: Id, new: &Value, findings: &mut Findings) {
        let expected = match (self.old.records.contains_key(&id), property) {
            (false, _) => id,
            // The catalog's own references are to definitions, which the table carries too.
            (true, Property::BuiltIn(_)) => match self.translation.definition(id) {
                Some(partner) => partner,
                None => return self.differs(Check::NamesALeftRecord, pair, property, findings),
            },
            (true, Property::Defined(_)) => match self.translation.record(id) {
                Some(partner) => partner,
                None => return self.differs(Check::NamesALeftRecord, pair, property, findings),
            },
        };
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
        let mut faults = Vec::new();
        self.json_faults(old, Some(new), &mut faults);
        for check in faults {
            self.differs(check, pair, property, findings);
        }
    }

    /// The scopes that a principal answers for stand as JSON in a string.
    fn check_serves(&self, pair: Pair, property: Property, old: &str, new: &Value, findings: &mut Findings) {
        let parsed = serde_json::from_str::<Json>(old).ok().filter(|json| self.holds_an_old_id(json));
        let Some(parsed) = parsed else {
            if new.as_text() != Some(old) {
                self.differs(Check::ValueDiffers, pair, property, findings);
            }
            return;
        };
        match new.as_text().and_then(|new| serde_json::from_str::<Json>(new).ok()) {
            Some(new) => self.check_json(pair, property, &parsed, &new, findings),
            None => self.differs(Check::ValueDiffers, pair, property, findings),
        }
    }

    /// An anchor's key is a hash over its repository's id, so it is another now. Both keys are worked out
    /// from the anchor's own values as they stand after the event that sets the key.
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
            let repository = self.translation.record(anchor.repository)?;
            Some((anchor.key_in(anchor.repository), anchor.key_in(repository)))
        });
        match keys {
            Some((key, key_now)) if key == old && new.as_text() == Some(&key_now) => {}
            _ => self.differs(Check::AnchorKeyNotOfItsAnchor, pair, property, findings),
        }
    }

    fn check_names_no_left_record(&self, old: &Value, pair: Pair, property: Property, findings: &mut Findings) {
        let mut faults = Vec::new();
        let is_left = |id| self.old.records.contains_key(&id) && self.translation.record(id).is_none();
        match (property, old) {
            (Property::Defined(_), Value::Reference(id)) if is_left(*id) => faults.push(Check::NamesALeftRecord),
            (_, Value::Json(json)) => self.json_faults(json, None, &mut faults),
            _ => {}
        }
        for check in faults.into_iter().filter(|check| *check == Check::NamesALeftRecord) {
            self.differs(check, pair, property, findings);
        }
    }

    /// What is wrong with `new` as what `old` has become. The ids that `old` holds are looked at though
    /// `new` has nothing in their place.
    fn json_faults(&self, old: &Json, new: Option<&Json>, faults: &mut Vec<Check>) {
        match old {
            Json::String(text) => match self.old_record(text) {
                Some(id) => match self.translation.record(id) {
                    None => faults.push(Check::NamesALeftRecord),
                    Some(partner) if new.and_then(Json::as_str) != Some(&partner.to_string()) => {
                        faults.push(Check::JsonIdDiffers);
                    }
                    Some(_) => {}
                },
                None if new != Some(old) => faults.push(Check::ValueDiffers),
                None => {}
            },
            Json::Array(items) => {
                let new = new.and_then(Json::as_array);
                if new.map(Vec::len) != Some(items.len()) {
                    faults.push(Check::ValueDiffers);
                }
                for (at, item) in items.iter().enumerate() {
                    self.json_faults(item, new.and_then(|new| new.get(at)), faults);
                }
            }
            Json::Object(members) => {
                let new = new.and_then(Json::as_object);
                if !new.is_some_and(|new| new.keys().eq(members.keys())) {
                    faults.push(Check::ValueDiffers);
                }
                for (key, member) in members {
                    if self.old_record(key).is_some() {
                        faults.push(Check::JsonKeyIsAnId);
                    }
                    self.json_faults(member, new.and_then(|new| new.get(key)), faults);
                }
            }
            Json::Null | Json::Bool(_) | Json::Number(_) if new != Some(old) => faults.push(Check::ValueDiffers),
            Json::Null | Json::Bool(_) | Json::Number(_) => {}
        }
    }

    /// The old record that `text` is, whole, the id of.
    fn old_record(&self, text: &str) -> Option<Id> {
        Id::from_text(text).filter(|id| self.old.records.contains_key(id))
    }

    fn holds_an_old_id(&self, json: &Json) -> bool {
        let mut found = false;
        each_string(json, &mut |text| found |= self.old_record(text).is_some());
        found
    }

    fn count_strings_like_ids(&self, property: Property, json: &Json, findings: &mut Findings) {
        let mut strangers = 0;
        each_string(json, &mut |text| {
            strangers += u64::from(Id::shapes(text) && self.old_record(text).is_none());
        });
        if strangers > 0 {
            let property = self.old.catalog.name_of(property);
            findings.count(format!("strings of an id's shape that name no old record: {property}"), strangers);
        }
    }
}

/// Every string in a JSON value, its keys among them.
fn each_string(json: &Json, seen: &mut impl FnMut(&str)) {
    match json {
        Json::String(text) => seen(text),
        Json::Array(items) => items.iter().for_each(|item| each_string(item, seen)),
        Json::Object(members) => {
            for (key, member) in members {
                seen(key);
                each_string(member, seen);
            }
        }
        Json::Null | Json::Bool(_) | Json::Number(_) => {}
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
