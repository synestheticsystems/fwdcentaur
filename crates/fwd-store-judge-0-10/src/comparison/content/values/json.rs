//! The rule for JSON, in a value and in a file: every string that is, whole, the id of an old record is the
//! partner's, and all else is the same.

use std::collections::BTreeMap;

use serde_json::Value as Json;

use crate::findings::Check;
use crate::store::{Id, Store};

pub struct JsonIds<'a> {
    old: &'a Store,
    /// Each old record that has a partner, with it.
    partners: &'a BTreeMap<Id, Id>,
}

impl<'a> JsonIds<'a> {
    pub fn new(old: &'a Store, partners: &'a BTreeMap<Id, Id>) -> Self {
        Self { old, partners }
    }

    /// What is wrong with `new` as what `old` has become. The ids that `old` holds are looked at though
    /// `new` has nothing in their place.
    pub fn faults(&self, old: &Json, new: Option<&Json>) -> Vec<Check> {
        let mut faults = Vec::new();
        self.find(old, new, &mut faults);
        faults
    }

    fn find(&self, old: &Json, new: Option<&Json>, faults: &mut Vec<Check>) {
        match old {
            Json::String(text) => match self.old_record(text) {
                Some(id) => match self.partners.get(&id) {
                    None => faults.push(Check::NamesARecordNotCarried),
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
                    self.find(item, new.and_then(|new| new.get(at)), faults);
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
                    self.find(member, new.and_then(|new| new.get(key)), faults);
                }
            }
            Json::Null | Json::Bool(_) | Json::Number(_) if new != Some(old) => faults.push(Check::ValueDiffers),
            Json::Null | Json::Bool(_) | Json::Number(_) => {}
        }
    }

    /// The old record that `text` is, whole, the id of.
    pub fn old_record(&self, text: &str) -> Option<Id> {
        Id::from_text(text).filter(|id| self.old.records.contains_key(id))
    }

    pub fn holds_an_old_id(&self, json: &Json) -> bool {
        let mut found = false;
        each_string(json, &mut |text| found |= self.old_record(text).is_some());
        found
    }
}

/// Every string in a JSON value, its keys among them.
pub fn each_string(json: &Json, seen: &mut impl FnMut(&str)) {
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
