//! Whether a store holds together by itself: its ids are the hashes of what they name, its events
//! follow one another, and what it holds at present is what its events give. Of the old store this
//! proves the judge's reading of it; of the new one, that it is a store.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::findings::{Check, Findings, Side};
use crate::store::{
    BuiltInProperty, Clock, Component, Edit, Event, FileError, Id, Property, Record, State, Store, StoreFile, Texts,
    Value, Written,
};

mod tables;

pub use tables::{check_rows, check_tables};

/// What holds for a store of either format.
pub fn check(store: &Store, side: Side, findings: &mut Findings) {
    for event in &store.events {
        check_event(store, event, side, findings);
    }
    for (id, record) in &store.records {
        let creations = store.events_of(record).filter(|event| event.is_creation()).count();
        match (&record.state, record.events.is_empty()) {
            (None, _) => findings.in_store(Check::RecordWithoutState, side, Some(*id), None),
            (Some(_), true) => findings.in_store(Check::StateWithoutEvents, side, Some(*id), None),
            (Some(state), false) => check_state(store, *id, record, state, side, findings),
        }
        if creations != 1 && !record.events.is_empty() {
            findings.in_store(Check::NotOneCreationEvent, side, Some(*id), None);
        }
    }
}

/// What holds for a store of the new format besides: its catalog defines all it uses under labels of
/// their own, its texts are what the events give, and its file is whole, with no entry in an ordered map, no
/// setting but the version, no trigger and no view.
pub fn check_new(store: &Store, file: &StoreFile, findings: &mut Findings) -> Result<(), FileError> {
    if file.integrity()? != ["ok"] {
        findings.in_store(Check::FileDamaged, Side::New, None, None);
    }
    if file.map_entries()? != 0 {
        findings.in_store(Check::OrderedMapHoldsEntries, Side::New, None, None);
    }
    for setting in file.settings_beside_the_version()? {
        findings.in_store(Check::SettingBesideTheVersion, Side::New, None, Some(setting));
    }
    for name in file.triggers_and_views()? {
        findings.in_store(Check::TriggerOrView, Side::New, None, Some(name));
    }
    check_catalog(store, findings);
    for (id, record) in &store.records {
        if let Some(state) = &record.state {
            check_texts(store, *id, record, state, findings);
        }
    }
    Ok(())
}

fn check_event(store: &Store, event: &Event, side: Side, findings: &mut Findings) {
    let mut fails = |check| findings.in_store(check, side, Some(event.id), None);
    if event.id != event.hash {
        fails(Check::EventIdNotItsHash);
    }
    if event.is_creation() && event.id != event.record {
        fails(Check::CreationNamesAnotherRecord);
    }
    match (event.is_creation(), event.parents.is_empty()) {
        (true, false) => fails(Check::CreationWithParents),
        (false, true) => fails(Check::UpdateWithoutParents),
        _ => {}
    }
    for (generation, parent) in &event.parents {
        match store.event(*parent) {
            Some(parent) if parent.record != event.record => fails(Check::ParentNotOfTheRecord),
            Some(parent) if parent.generation() != *generation => fails(Check::ParentAtAnotherGeneration),
            Some(_) => {}
            None => fails(Check::ParentNotOfTheRecord),
        }
    }
    if event.attested {
        fails(Check::Attested);
    }
    if event.names_author {
        fails(Check::AuthorNamed);
    }
    for (property, value) in event.entries() {
        check_kind(store, event.id, *property, value.as_ref(), side, findings);
    }
    for key in event.text_changes().flat_map(|change| change.edit.keys()) {
        check_text_key(store, event.id, key, side, findings);
    }
}

fn check_state(store: &Store, id: Id, record: &Record, state: &State, side: Side, findings: &mut Findings) {
    if state.attested {
        findings.in_store(Check::Attested, side, Some(id), None);
    }
    if state.head != last_events(store, record) {
        findings.in_store(Check::HeadNotTheLastEvents, side, Some(id), None);
    }
    for (property, written) in &state.values {
        check_kind(store, id, *property, written.value.as_ref(), side, findings);
    }
    for key in state.texts.keys() {
        check_text_key(store, id, *key, side, findings);
    }
    let given = values_given(store, record);
    let properties: BTreeSet<&Property> = given.keys().chain(state.values.keys()).collect();
    for property in properties {
        if given.get(property) != state.values.get(property) {
            let name = store.catalog.name_of(*property);
            findings.in_store(Check::PresentValueNotOfEvents, side, Some(id), Some(name));
        }
    }
}

/// The events of the record that no other event of it names, in the order a clock has them.
fn last_events(store: &Store, record: &Record) -> Clock {
    let named: BTreeSet<Id> = store.events_of(record).flat_map(|event| &event.parents).map(|(_, id)| *id).collect();
    let last = store.events_of(record).filter(|event| !named.contains(&event.id));
    let mut last: Clock = last.map(|event| (event.generation(), event.id)).collect();
    last.sort_unstable_by_key(|(_, id)| *id);
    last
}

/// The last-writer-wins values that the record's events give: of all that write a property, the one at
/// the highest generation has it, and of those the one with the highest id.
fn values_given(store: &Store, record: &Record) -> BTreeMap<Property, Written> {
    let mut given = BTreeMap::new();
    for event in store.events_of(record) {
        for (property, value) in event.entries() {
            let written = Written { value: value.clone(), generation: event.generation(), event: event.id };
            given.insert(*property, written);
        }
    }
    given
}

/// Whether a value set under `property` is of the kind its definition declares; a cleared one is of any.
fn check_kind(store: &Store, id: Id, property: Property, value: Option<&Value>, side: Side, findings: &mut Findings) {
    let mut fails = |check| findings.in_store(check, side, Some(id), Some(store.catalog.name_of(property)));
    let declared = match property {
        Property::BuiltIn(built_in) => type_of_built_in(built_in),
        Property::Defined(definition) => {
            let Some(definition) = store.catalog.properties.get(&definition) else {
                return fails(Check::KeyNotInCatalog);
            };
            if definition.backend.as_deref() != Some("lww") {
                fails(Check::BackendNotAsDeclared);
            }
            definition.value_type.as_deref()
        }
    };
    if value.is_some_and(|value| Some(value.declared_type()) != declared) {
        fails(Check::KindNotAsDeclared);
    }
}

fn type_of_built_in(property: BuiltInProperty) -> Option<&'static str> {
    Some(match property {
        BuiltInProperty::Item | BuiltInProperty::Label | BuiltInProperty::Name => "string",
        BuiltInProperty::Backend | BuiltInProperty::ValueType => "string",
        BuiltInProperty::MintedFor | BuiltInProperty::TargetModel => "entityid",
        BuiltInProperty::Model | BuiltInProperty::Property => "entityid",
        BuiltInProperty::Optional => "bool",
    })
}

fn check_text_key(store: &Store, id: Id, key: Id, side: Side, findings: &mut Findings) {
    let check = match store.catalog.properties.get(&key) {
        None => Check::KeyNotInCatalog,
        Some(definition) if definition.backend.as_deref() != Some("yrs") => Check::BackendNotAsDeclared,
        Some(_) => return,
    };
    findings.in_store(check, side, Some(id), Some(store.catalog.name_of(Property::Defined(key))));
}

fn check_catalog(store: &Store, findings: &mut Findings) {
    for (id, record) in &store.records {
        for component in &record.components {
            if matches!(component, Component::Defined(id) if !store.catalog.components.contains_key(id)) {
                let name = store.catalog.name_of_component(*component);
                findings.in_store(Check::ComponentNotInCatalog, Side::New, Some(*id), Some(name));
            }
        }
    }
    let mut labelled: HashMap<Option<&str>, Id> = HashMap::new();
    for (id, definition) in &store.catalog.components {
        if labelled.insert(definition.label.as_deref(), *id).is_some() {
            findings.in_store(Check::LabelOfTwoComponents, Side::New, Some(*id), definition.label.clone());
        }
    }
}

/// Whether the record's texts are what its events' edits give when they are made again, each edit with
/// its writers and clocks. An edit that `yrs` refuses, or that waits for one that is not there, gives none.
fn check_texts(store: &Store, id: Id, record: &Record, state: &State, findings: &mut Findings) {
    let replayed = Texts::new();
    let mut changes = store.events_of(record).flat_map(|event| event.text_changes()).peekable();
    let has_changes = changes.peek().is_some();
    let edit =
        changes.try_for_each(|change| replayed.apply(&change.bytes)).and_then(|()| Edit::read(&replayed.state()));
    if (has_changes || !state.text_bytes.is_empty()) && !edit.is_ok_and(|edit| edit == state.edit) {
        findings.in_store(Check::TextNotOfEvents, Side::New, Some(id), None);
    }
}

#[cfg(test)]
mod tests;
