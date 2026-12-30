//! What fwd itself does with a store that was carried over. What it is to read there comes from the former store,
//! with the ids that the conversion gave.

mod catalog;
mod holds;
mod intentions;
mod printed;
mod whole;

use ankurah::EntityId;
use fwd_core::project_graph::ProjectGraph;
use serde_json::{json, Value as Json};

use super::*;
use crate::carry::c8df01cc::survey::Record;
use crate::testing::converted::{Converted, FIXTURE};

/// The one of `projects` that `record` of the former store of `converted` belongs to.
fn project_of<'p>(converted: &Converted, record: &Id32, projects: &'p [ProjectGraph]) -> &'p ProjectGraph {
    let project = converted.conversion.kinds.project_record_of(record).unwrap();
    projects.iter().find(|graph| graph.record() == converted.new_id(&project)).unwrap()
}

/// A record of the fixture `migrated` as the former store has it.
struct Former<'a> {
    names: &'a MadeStore,
    label: &'a str,
    record: &'static Record,
}

/// The records of the former store that are in the component labelled `label`.
fn former<'a>(names: &'a MadeStore, label: &'a str) -> Vec<Former<'a>> {
    let component = names.component(label);
    let members = FIXTURE.old.records.iter().filter(|record| record.memberships.contains(&component));
    members.map(|record| Former { names, label, record }).collect()
}

impl Former<'_> {
    /// Its id in the new store.
    fn id(&self) -> EntityId {
        FIXTURE.new_id(&self.record.id)
    }

    /// What it says under the property `name` of its component, an id as the one that the new store has for it, also
    /// where it is a whole string of a JSON value. One inside a text stays as it was typed. Null where there is
    /// nothing, but for a collaborative text, which is an empty one then.
    fn said(&self, name: &str) -> Json {
        let property = self.names.property(&format!("{}.{name}", self.label));
        let Old::EntityId(definition) = property else { unreachable!() };
        if FIXTURE.old.catalog.properties[&definition].backend == "yrs" {
            return json!(self.record.text(&property).unwrap().unwrap_or_default());
        }
        match self.record.value(&property) {
            None => Json::Null,
            Some(OldValue::Bool(is_so)) => json!(is_so),
            Some(OldValue::I64(number)) => json!(number),
            Some(OldValue::String(string)) => json!(string),
            Some(OldValue::EntityId(id)) => json!(FIXTURE.new_id(id).to_base64()),
            Some(OldValue::Json(bytes)) => with_new_ids(serde_json::from_slice(bytes).unwrap()),
            Some(other) => panic!("{name}: {other:?}"),
        }
    }
}

/// `json` with the new id of a record for each of its strings that is, whole, the id that the record had.
fn with_new_ids(json: Json) -> Json {
    let new_id = |string: &str| {
        let old = Id32::from_base64(string).ok()?;
        FIXTURE.conversion.translation.record_ids.get(&old).map(EntityId::to_base64)
    };
    match json {
        Json::String(string) => Json::String(new_id(&string).unwrap_or(string)),
        Json::Array(items) => items.into_iter().map(with_new_ids).collect(),
        Json::Object(entries) => entries.into_iter().map(|(key, value)| (key, with_new_ids(value))).collect(),
        other => other,
    }
}
