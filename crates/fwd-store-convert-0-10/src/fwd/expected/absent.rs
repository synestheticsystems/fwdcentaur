//! The references to records that the store does not hold. Each is carried as it is, and fwd may still find
//! what it means: a record that had another id before keeps it as a former id.

use std::collections::HashMap;

use ankurah::{EntityId, PropertyId, Value};

use crate::carry::translation::{AbsentReference, Present, Translation};
use crate::fwd::former::kinds::Kind;
use crate::fwd::former::own::Own;

#[derive(Debug, PartialEq, Eq)]
pub struct Absent {
    pub reference: AbsentReference,
    /// The new ids of the records that had the id before.
    pub had_by: Vec<EntityId>,
}

/// The records that had other ids before, by those ids.
#[derive(Debug)]
pub struct FormerIds {
    /// The properties of a former id that hold the id and the record it was. None in a store without them.
    properties: Option<[PropertyId; 2]>,
    records: HashMap<String, Vec<EntityId>>,
}

impl FormerIds {
    pub fn of(own: &Own, translation: &Translation) -> Self {
        let new = |name| {
            let old = own.property(Kind::FormerId.component(), name)?;
            translation.record_ids.get(&old).map(|new| PropertyId::EntityId(*new))
        };
        let properties = new("former").zip(new("record")).map(|(former, record)| [former, record]);
        Self { properties, records: HashMap::new() }
    }

    /// Takes in a former id that is carried.
    pub fn add(&mut self, former_id: &Present) {
        let Some([former, record]) = &self.properties else { return };
        if let (Some(id), Some(Value::Ref(record))) = (former_id.text(former), former_id.value(record)) {
            self.records.entry(id).or_default().push(*record);
        }
    }

    pub fn of_each(&self, references: &[AbsentReference]) -> Vec<Absent> {
        let had_by = |id: &str| self.records.get(id).cloned().unwrap_or_default();
        let absent =
            |reference: &AbsentReference| Absent { reference: *reference, had_by: had_by(&reference.to.to_base64()) };
        references.iter().map(absent).collect()
    }
}
