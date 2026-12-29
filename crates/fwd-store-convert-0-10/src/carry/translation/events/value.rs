//! What a value becomes. Only the ids of records change, wherever a value holds one: a reference, a
//! string anywhere in JSON that is an id and nothing else, and what the plan says of a property.

use ankurah::{EntityId, Value};
use serde_json::Value as Json;

use crate::carry::c8df01cc::shapes::{self as old, Id32};
use crate::carry::c8df01cc::survey::Record;
use crate::carry::translation::findings::cannot_carry::CannotCarry;
use crate::carry::translation::findings::met::{AbsentReference, Met};
use crate::carry::translation::new_ids::{Named, NewIds};
use crate::carry::translation::plan::{HoldsIds, ValuesAfter, WorkOut};

/// The values of one event.
pub(super) struct Values<'a> {
    pub ids: &'a NewIds<'a>,
    pub record: &'a Record,
    pub event: Id32,
    pub met: &'a mut Met,
}

impl Values<'_> {
    pub fn translate(&mut self, property: &old::PropertyId, value: &old::Value) -> Result<Value, CannotCarry> {
        Ok(match (rule_of(self.ids, property), value) {
            (Some(HoldsIds::WorkedOut(work_out)), _) => self.worked_out(property, work_out)?,
            (Some(HoldsIds::JsonAsText), old::Value::String(text)) => Value::String(self.json_as_text(property, text)?),
            (_, old::Value::I16(number)) => Value::I16(*number),
            (_, old::Value::I32(number)) => Value::I32(*number),
            (_, old::Value::I64(number)) => Value::I64(*number),
            (_, old::Value::F64(number)) => Value::F64(*number),
            (_, old::Value::Bool(truth)) => Value::Bool(*truth),
            (_, old::Value::String(string)) => Value::String(self.string(property, string)?),
            (_, old::Value::EntityId(id)) => Value::Ref(self.reference(property, id)?),
            (_, old::Value::Object(bytes)) => Value::Object(bytes.clone()),
            (_, old::Value::Binary(bytes)) => Value::Binary(bytes.clone()),
            (_, old::Value::Json(bytes)) => Value::Json(self.json(property, bytes)?),
        })
    }

    /// A string is carried as it is, also one that is the id of a carried record: only the application that wrote
    /// it knows whether it was meant as one. The id of a record that is not carried is refused here too, since
    /// nothing in the new store could tell what it named.
    fn string(&mut self, property: &old::PropertyId, string: &str) -> Result<String, CannotCarry> {
        if self.ids.is_a_carried_record(string)? {
            *self.met.ids_as_strings.entry(*property).or_default() += 1;
        }
        Ok(string.to_owned())
    }

    fn reference(&mut self, property: &old::PropertyId, id: &Id32) -> Result<EntityId, CannotCarry> {
        Ok(self.ids.reference(id)?.unwrap_or_else(|| {
            let (record, event) = (self.record.id, self.event);
            self.met.absent_references.push(AbsentReference { record, event, property: *property, to: *id });
            EntityId::from_bytes(id.0)
        }))
    }

    fn json(&mut self, property: &old::PropertyId, bytes: &[u8]) -> Result<Json, CannotCarry> {
        let mut json =
            serde_json::from_slice(bytes).map_err(|error| CannotCarry::Json { property: *property, error })?;
        // Ankurah 0.10 writes such a value as serde_json does, so one that was written otherwise would be
        // carried altered.
        if Json::to_string(&json).as_bytes() != bytes {
            return Err(CannotCarry::JsonNotAsWritten { property: *property });
        }
        self.repoint(property, &mut json)?;
        Ok(json)
    }

    /// Text that names no record stays byte for byte, however it is written. One that names a record is refused
    /// where it is not as serde_json writes it: written anew it could lose a member that is given twice, or the
    /// digits of a large number, and one that serde_json does not read would keep the old id.
    fn json_as_text(&mut self, property: &old::PropertyId, text: &str) -> Result<String, CannotCarry> {
        let Ok(mut json) = serde_json::from_str(text) else {
            if self.has_a_record_in_quotation_marks(text) {
                return Err(CannotCarry::JsonNotAsWritten { property: *property });
            }
            *self.met.no_json.entry(*property).or_default() += 1;
            return self.string(property, text);
        };
        let as_written = Json::to_string(&json) == text;
        let names_a_record = self.repoint(property, &mut json)?;
        if as_written {
            return Ok(json.to_string());
        }
        // A member that is given twice is in `json` once, so the text itself is asked too.
        match names_a_record || self.has_a_record_in_quotation_marks(text) {
            true => Err(CannotCarry::JsonNotAsWritten { property: *property }),
            false => Ok(text.to_owned()),
        }
    }

    /// Whether the id of a record stands between two quotation marks of `text`, for what of it no parsed JSON shows.
    /// An id that is written with an escape is not seen.
    fn has_a_record_in_quotation_marks(&self, text: &str) -> bool {
        let from_the_first = text.split_once('"').map(|(_, rest)| rest);
        let to_the_last = from_the_first.and_then(|rest| rest.rsplit_once('"'));
        to_the_last
            .is_some_and(|(marked, _)| marked.split('"').any(|part| self.ids.record_of_the_store(part).is_some()))
    }

    /// Writes the new id of a record for its old one wherever a string of `json` is that id. Says whether
    /// one was.
    fn repoint(&mut self, property: &old::PropertyId, json: &mut Json) -> Result<bool, CannotCarry> {
        let mut changed = false;
        match json {
            Json::String(string) => {
                let Some(named) = self.ids.named(string)? else { return Ok(false) };
                let met = self.met.ids_in_values.entry(*property).or_default();
                match named {
                    Named::Record(new) => {
                        met.of_records += 1;
                        *string = new.to_base64();
                        changed = true;
                    }
                    Named::Event => met.of_events += 1,
                    Named::Nothing => met.of_nothing += 1,
                }
            }
            Json::Array(items) => {
                for item in items {
                    changed |= self.repoint(property, item)?;
                }
            }
            Json::Object(entries) => {
                for (key, value) in entries.iter_mut() {
                    if let Some(id) = self.ids.record_of_the_store(key) {
                        return Err(CannotCarry::IdIsKey { property: *property, id });
                    }
                    changed |= self.repoint(property, value)?;
                }
            }
            Json::Null | Json::Bool(_) | Json::Number(_) => {}
        }
        Ok(changed)
    }

    fn worked_out(&mut self, property: &old::PropertyId, work_out: &WorkOut) -> Result<Value, CannotCarry> {
        let after = self.record.values_after(&self.event);
        let mut values = ValuesAfter { old: Default::default(), new: Default::default() };
        // What these hold is met where an event writes it, and not here.
        let mut elsewhere = Values { met: &mut Met::default(), ..*self };
        for (of, value) in after {
            if !matches!(rule_of(self.ids, &of), Some(HoldsIds::WorkedOut(_))) {
                values.new.insert(of, elsewhere.translate(&of, value)?);
            }
            values.old.insert(of, value.clone());
        }
        work_out(&values).map_err(|error| CannotCarry::NotWorkedOut { property: *property, error })
    }
}

fn rule_of<'a>(ids: &NewIds<'a>, property: &old::PropertyId) -> Option<&'a HoldsIds> {
    match property {
        old::PropertyId::EntityId(id) => ids.plan.holds_ids.get(id),
        old::PropertyId::Id | old::PropertyId::System(_) => None,
    }
}

/// The records whose new ids are written where `value` has their old ones inside it.
pub(super) fn records_named(ids: &NewIds, property: &old::PropertyId, value: &old::Value) -> Vec<Id32> {
    let json: Option<Json> = match (value, rule_of(ids, property)) {
        (old::Value::Json(bytes), _) => serde_json::from_slice(bytes).ok(),
        (old::Value::String(text), Some(HoldsIds::JsonAsText)) => serde_json::from_str(text).ok(),
        _ => None,
    };
    let mut named = Vec::new();
    let mut open: Vec<&Json> = json.iter().collect();
    while let Some(value) = open.pop() {
        match value {
            Json::String(string) => named.extend(ids.record_of_the_store(string)),
            Json::Array(items) => open.extend(items),
            Json::Object(entries) => open.extend(entries.values()),
            Json::Null | Json::Bool(_) | Json::Number(_) => {}
        }
    }
    named
}
