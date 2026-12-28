//! The records by which fwd finds one that was cited by the id it had in the old store.

use ankurah::proto::Event;
use ankurah::Value;

use super::nonce;
use super::places::Places;
use crate::carry::added::NewRecord;
use crate::carry::c8df01cc::shapes::Id32;
use crate::carry::change::WriteError;
use crate::fwd::former::kinds::{Kind, Kinds, PROJECT_OF};

/// One for each record of `kinds` that can have been cited, in the order of the old ids as text.
pub fn former_ids(places: &Places, kinds: &Kinds, time: u64) -> Result<Vec<Event>, WriteError> {
    let mut cited: Vec<(String, Id32)> = kinds.citable().map(|old| (old.to_base64(), old)).collect();
    if cited.is_empty() {
        return Ok(Vec::new());
    }
    cited.sort();
    let label = Kind::FormerId.component();
    let [project, record, former] = [PROJECT_OF, "record", "former"].map(|name| places.property(label, name));
    let components = vec![places.component(label)];
    let reference = |old: &Id32| Some(Value::Ref(places.translation.record_ids[old]));
    let former_id = |(text, old): (String, Id32)| {
        let of = kinds.project_record_of(&old).expect("a record that belongs to a project");
        let made = NewRecord {
            entries: [(project, reference(&of)), (record, reference(&old))].into(),
            text: Some((former, text)),
            components: components.clone(),
        };
        made.creation(nonce("former id", &old.0), time)
    };
    cited.into_iter().map(former_id).collect()
}

#[cfg(test)]
mod tests;
