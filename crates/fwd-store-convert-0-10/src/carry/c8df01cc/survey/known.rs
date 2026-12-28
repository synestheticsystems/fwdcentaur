//! What a store holds that whoever carries it has not been told of. A kind of record, or a word, that
//! the conversion has no translation for must stop it: carried as if it were known, it would be found
//! wrong only once something reads the new store.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use super::{ComponentName, Survey};
use crate::carry::c8df01cc::shapes::{Id32, ModelId, PropertyId, Value};

/// What a store may hold.
#[derive(Debug, Clone)]
pub struct Known {
    /// Every component a record may be in.
    pub components: BTreeSet<ComponentName>,
    /// The properties whose values are words of a fixed set.
    pub words: Vec<FixedWords>,
    pub placed: PlacedKinds,
}

/// The words a build reads under one property, declared by `component` as `property`.
#[derive(Debug, Clone)]
pub struct FixedWords {
    pub component: ComponentName,
    pub property: String,
    pub words: BTreeSet<String>,
}

/// The kinds of record that one component, `by`, places, and that differ in the one component of
/// `marks` each carries.
#[derive(Debug, Clone)]
pub struct PlacedKinds {
    pub by: ComponentName,
    pub marks: BTreeSet<ComponentName>,
}

/// Something in a store that [`Known`] does not cover, with how many records have it and the first
/// of them.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Unknown {
    #[error(
        "{records} record(s) in the component {component}, for which there is no translation; the first is {first}"
    )]
    Component { component: String, records: usize, first: Id32 },
    #[error("{records} record(s) hold {word:?} under {property}, which is not one of its words; the first is {first}")]
    Word { property: String, word: String, records: usize, first: Id32 },
    #[error("{records} record(s) that the component {by} places carry no component that says of which kind they are; the first is {first}")]
    PlacedOfNoKind { by: ComponentName, records: usize, first: Id32 },
    #[error("{records} record(s) that the component {by} places carry the components of two kinds or more; the first is {first}")]
    PlacedOfSeveralKinds { by: ComponentName, records: usize, first: Id32 },
}

/// Everything in a store that [`Known`] does not cover.
#[derive(Debug, thiserror::Error)]
pub struct UnknownKinds(pub Vec<Unknown>);

impl fmt::Display for UnknownKinds {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the store holds what is not known here:")?;
        self.0.iter().try_for_each(|unknown| write!(f, "\n  {unknown}"))
    }
}

/// The words a store holds under one property, each with its count. A cleared value is no word.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct StoredWords {
    /// The words that records have now, and how many have each.
    pub present: BTreeMap<String, Holders>,
    /// The words that no record has now, and how many events wrote each. Such an event is carried as
    /// it is and nothing reads it, so one of these refuses nothing.
    pub in_earlier_events_alone: BTreeMap<String, usize>,
}

/// How many records have something, and the first of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Holders {
    pub records: usize,
    pub first: Id32,
}

fn count<K: Ord>(holders: &mut BTreeMap<K, Holders>, key: K, record: Id32) {
    holders.entry(key).or_insert(Holders { records: 0, first: record }).records += 1;
}

impl Survey {
    /// Refuses a store that holds a record in a component `known` does not have, a present value that
    /// is none of the words given for its property, or a placed record that does not carry exactly one
    /// of the components that tell the placed kinds apart.
    pub fn require_known(&self, known: &Known) -> Result<(), UnknownKinds> {
        let mut unknown = Vec::new();
        for (component, Holders { records, first }) in self.components() {
            if !known.components.contains(&self.catalog.component_name(&component)) {
                let component = self.catalog.model_label(&component);
                unknown.push(Unknown::Component { component, records, first });
            }
        }
        for FixedWords { component, property, words } in &known.words {
            for id in self.catalog.properties_named(component, property) {
                for (word, Holders { records, first }) in self.words_of(&id).present {
                    if !words.contains(&word) {
                        let property = self.catalog.property_label(&id);
                        unknown.push(Unknown::Word { property, word, records, first });
                    }
                }
            }
        }
        unknown.extend(self.placed_of_no_one_kind(&known.placed));
        if unknown.is_empty() {
            Ok(())
        } else {
            Err(UnknownKinds(unknown))
        }
    }

    /// How many records are in each component that has one.
    pub fn components(&self) -> BTreeMap<ModelId, Holders> {
        let mut components = BTreeMap::new();
        for record in &self.records {
            record.memberships.iter().for_each(|component| count(&mut components, *component, record.id));
        }
        components
    }

    pub fn words_of(&self, property: &PropertyId) -> StoredWords {
        let mut words = StoredWords::default();
        for record in &self.records {
            if let Some(value) = record.value(property) {
                count(&mut words.present, word(value), record.id);
            }
        }
        for write in self.records.iter().flat_map(|record| &record.writes).filter(|write| write.property == *property) {
            let Some(word) = write.value.as_ref().map(word) else { continue };
            if !words.present.contains_key(&word) {
                *words.in_earlier_events_alone.entry(word).or_default() += 1;
            }
        }
        words
    }

    fn placed_of_no_one_kind(&self, placed: &PlacedKinds) -> impl Iterator<Item = Unknown> {
        let by = placed.by.clone();
        let mut by_marks: BTreeMap<bool, Holders> = BTreeMap::new();
        for record in &self.records {
            let names = || record.memberships.iter().map(|component| self.catalog.component_name(component));
            if !names().any(|name| name == placed.by) {
                continue;
            }
            match names().filter(|name| placed.marks.contains(name)).count() {
                1 => {}
                marks => count(&mut by_marks, marks > 1, record.id),
            }
        }
        by_marks.into_iter().map(move |(several, Holders { records, first })| match several {
            false => Unknown::PlacedOfNoKind { by: by.clone(), records, first },
            true => Unknown::PlacedOfSeveralKinds { by: by.clone(), records, first },
        })
    }
}

/// A value as a word. One of another kind than a string is no word of any set, and is named as it is.
fn word(value: &Value) -> String {
    match value {
        Value::String(word) => word.clone(),
        other => format!("{other:?}"),
    }
}

#[cfg(test)]
mod tests;
