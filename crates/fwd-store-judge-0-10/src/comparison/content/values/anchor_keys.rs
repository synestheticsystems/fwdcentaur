//! The key of a code anchor: a hash over what the anchor is on, its repository's id among it, by which
//! fwd finds an anchor it made before.

use std::collections::BTreeMap;

use crate::definitions::own_property;
use crate::sha256;
use crate::store::{Event, Id, Property, Store, Value};

/// The key of an anchor and the properties that it is made of. The old catalog may lack one of these: the key is then
/// a key still, and one that is made of what is not there cannot be its anchor's.
pub struct AnchorProperties {
    pub key: Property,
    repository: Option<Property>,
    path: Option<Property>,
    basis: Option<Property>,
    first_line: Option<Property>,
    last_line: Option<Property>,
    /// Not in a store whose anchors were all made before a whole file could be anchored.
    whole_file: Option<Property>,
}

/// What an anchor's key is a hash over.
pub struct Anchor {
    pub repository: Id,
    path: String,
    basis: String,
    /// The first and the last line; none for a whole file.
    lines: Option<(i64, i64)>,
}

impl AnchorProperties {
    pub fn of(old: &Store) -> Option<Self> {
        let property = |name| own_property(old, "codeanchor", name);
        Some(Self {
            key: property("anchor_key")?,
            repository: property("repo"),
            path: property("path"),
            basis: property("basis_blob"),
            first_line: property("start_line"),
            last_line: property("end_line"),
            whole_file: property("whole_file"),
        })
    }

    /// The anchor as it stands after `event`: what the event and all it follows give, or `None` where they
    /// do not give all that a key is made of.
    pub fn after(&self, old: &Store, event: &Event) -> Option<Anchor> {
        let values = values_after(old, event);
        let value = |property: Option<Property>| values.get(&property?).copied().flatten();
        let text = |property| value(property).and_then(Value::as_text).map(str::to_owned);
        let number = |property| match value(property) {
            Some(Value::I64(number)) => Some(*number),
            _ => None,
        };
        let whole = value(self.whole_file) == Some(&Value::Bool(true));
        Some(Anchor {
            repository: value(self.repository)?.as_reference()?,
            path: text(self.path)?,
            basis: text(self.basis)?,
            lines: if whole { None } else { Some((number(self.first_line)?, number(self.last_line)?)) },
        })
    }
}

impl Anchor {
    pub fn key_in(&self, repository: Id) -> String {
        let lines = self.lines.map(|(first, last)| format!("{first}-{last}")).unwrap_or_default();
        // The fifth part is empty in every key that fwd makes.
        let parts = [&repository.to_string(), &self.path, &self.basis, &lines, ""].join("\0");
        format!("fwd-anchor:1:{}", sha256::of_bytes(parts))
    }
}

/// The last-writer-wins values that `event` and every event before it in its record's history give.
fn values_after<'a>(old: &'a Store, event: &'a Event) -> BTreeMap<Property, Option<&'a Value>> {
    let mut history = BTreeMap::new();
    let mut waiting = vec![event];
    while let Some(event) = waiting.pop() {
        if history.insert((event.generation(), event.id), event).is_none() {
            waiting.extend(event.parents.iter().filter_map(|(_, parent)| old.event(*parent)));
        }
    }
    let entries = history.into_values().flat_map(Event::entries);
    entries.map(|(property, value)| (*property, value.as_ref())).collect()
}
