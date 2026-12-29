//! What fwd itself does with a store that was carried over. What it is to read there comes from the former store,
//! with the ids that the conversion gave.

mod catalog;
mod intentions;
mod whole;

use ankurah::EntityId;
use fwd_core::project_graph::ProjectGraph;
use serde_json::{json, Value as Json};

use super::*;
use crate::carry::c8df01cc::survey::Record;
use crate::testing::converted::FIXTURE;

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

    /// The one of `projects` that it belongs to.
    fn project<'p>(&self, projects: &'p [ProjectGraph]) -> &'p ProjectGraph {
        let project = FIXTURE.conversion.kinds.project_record_of(&self.record.id).unwrap();
        projects.iter().find(|graph| graph.record() == FIXTURE.new_id(&project)).unwrap()
    }

    /// What it says under the property `name` of its component, an id as the one that the new store has for it. Null
    /// where there is nothing, but for a collaborative text, which is an empty one then.
    fn said(&self, name: &str) -> Json {
        let property = self.names.property(&format!("{}.{name}", self.label));
        let Old::EntityId(definition) = property else { unreachable!() };
        if FIXTURE.old.catalog.properties[&definition].backend == "yrs" {
            return json!(self.record.text(&property).unwrap().unwrap_or_default());
        }
        match self.record.value(&property) {
            None => Json::Null,
            Some(OldValue::I64(number)) => json!(number),
            Some(OldValue::String(string)) => json!(string),
            Some(OldValue::EntityId(id)) => json!(FIXTURE.new_id(id).to_base64()),
            Some(OldValue::Json(bytes)) => serde_json::from_slice(bytes).unwrap(),
            Some(other) => panic!("{name}: {other:?}"),
        }
    }
}
