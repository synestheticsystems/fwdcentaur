//! The key of an anchor, which is made anew from what the anchor is on.

use std::collections::BTreeSet;

use super::faults_with_value;
use crate::findings::Check;
use crate::raw_bytes::sha256;
use crate::store::{BuiltInProperty, Component, Event, Id, Operation, Property, Store, Value};
use crate::test_stores::carried::{carried, entries, faults, own_property, partner, record, Events, OLD};

#[test]
fn an_anchor_key_over_the_old_repository_is_a_fault() {
    let anchor = OLD.records[&record("tides.txt")].clone();
    let key = own_property(&OLD, "codeanchor", "anchor_key");
    let old = anchor.value(Property::Defined(key)).unwrap().clone();
    let found = faults_with_value(("codeanchor", "anchor_key"), None, |value| *value = old.clone());
    assert_eq!(found, [Check::AnchorKeyNotOfItsAnchor].into());
}

#[test]
fn an_old_anchor_key_that_is_not_its_anchor_s_is_a_fault() {
    let mut old = Events::of(&OLD);
    let key = old.values(own_property(&OLD, "codeanchor", "anchor_key")).find_map(|(_, value)| value.as_mut());
    *key.unwrap() = Value::Text("fwd-anchor:1:0".to_owned());
    assert_eq!(faults(&old.store(), &carried(&OLD).store()), [Check::AnchorKeyNotOfItsAnchor].into());
}

#[test]
fn the_key_of_an_anchor_that_a_later_event_moved_is_made_of_what_it_was_on_before() {
    let anchor = record("tides.txt");
    let of = |name| Property::Defined(own_property(&OLD, "codeanchor", name));
    let value = |name| OLD.records[&anchor].value(of(name)).unwrap();
    let (Value::I64(first), Value::I64(last)) = (value("start_line"), value("end_line")) else { panic!("no lines") };
    let (repository, basis) = (value("repo").as_reference().unwrap(), value("basis_blob").as_text().unwrap());
    let digits = sha256::of_bytes(format!("{repository}\0moved.txt\0{basis}\0{first}-{last}\0"));
    let text = |text: &str| Some(Value::Text(text.to_owned()));
    let mut old = Events::of(&OLD);
    let before = OLD.events_of(&OLD.records[&anchor]).last().unwrap().id;
    let changes = [(of("path"), text("moved.txt")), (of("anchor_key"), text(&format!("fwd-anchor:1:{digits}")))];
    let moved = old.event_after(before, changes.into());
    old.events.push(moved);
    let old = old.store();
    let new = carried(&old).store();
    let key = Property::Defined(partner(own_property(&OLD, "codeanchor", "anchor_key")));
    let keys = new.events_of(&new.records[&partner(anchor)]).flat_map(|event| event.entries());
    let keys: Vec<_> = keys.filter(|(property, _)| **property == key).map(|(_, value)| value).collect();
    assert!(keys.len() == 2 && keys[0] != keys[1], "{keys:?}");
    assert_eq!(faults(&old, &new), [].into());
}

/// Has each anchor of the store be made on a whole file, with the key that it has in its repository then, and changed
/// by nothing since. One of the fixture's was made without a basis, which a key is made of, so each is given one.
fn anchor_whole_files(old: &mut Events) {
    let anchors = Component::Defined(OLD.catalog.labelled("codeanchor").next().unwrap());
    let is_anchor = |event: &Event| OLD.records[&event.record].components.contains(&anchors);
    old.events.retain(|event| event.is_creation() || !is_anchor(event));
    let of = |name| Property::Defined(own_property(&OLD, "codeanchor", name));
    let basis = "b10b";
    for event in old.events.iter_mut().filter(|event| is_anchor(event)) {
        let entries = entries(event);
        let repository = entries[&of("repo")].as_ref().and_then(Value::as_reference).unwrap();
        let path = entries[&of("path")].as_ref().and_then(Value::as_text).unwrap();
        let key = format!("fwd-anchor:1:{}", sha256::of_bytes(format!("{repository}\0{path}\0{basis}\0\0")));
        entries.extend([
            (of("whole_file"), Some(Value::Bool(true))),
            (of("basis_blob"), Some(Value::Text(basis.to_owned()))),
            (of("anchor_key"), Some(Value::Text(key))),
        ]);
    }
}

#[test]
fn the_key_of_an_anchor_in_a_repository_that_the_old_store_does_not_hold_stays_as_it_is() {
    let anchor = record("tides.txt");
    let mut old = Events::of(&OLD);
    let repository = Property::Defined(own_property(&OLD, "codeanchor", "repo"));
    entries(old.event(anchor)).insert(repository, Some(Value::Reference(Id([3; 32])))).unwrap();
    anchor_whole_files(&mut old);
    let old = old.store();
    let mut new = carried(&old);
    let key = own_property(&OLD, "codeanchor", "anchor_key");
    let (before, now) = (&old.records[&anchor], new.event(partner(anchor)));
    assert_eq!(before.value(Property::Defined(key)), entries(now)[&Property::Defined(partner(key))].as_ref());
    assert_eq!(faults(&old, &new.store()), [].into());
    *new.values(partner(key)).find(|(event, _)| *event == partner(anchor)).unwrap().1 =
        Some(Value::Text("fwd-anchor:1:0".to_owned()));
    assert_eq!(faults(&old, &new.store()), [Check::AnchorKeyNotOfItsAnchor].into());
}

/// Takes the definitions of the properties out of the store, with what declares them and all that stands under them.
fn undefine(events: &mut Events, properties: &BTreeSet<Id>) {
    let declared = |(property, value): (&Property, &Option<Value>)| {
        let named = value.as_ref().and_then(Value::as_reference);
        *property == Property::BuiltIn(BuiltInProperty::Property) && named.is_some_and(|id| properties.contains(&id))
    };
    events.events.retain(|event| !properties.contains(&event.record) && !event.entries().any(declared));
    let operations = events.events.iter_mut().flat_map(|event| &mut event.operations);
    for changes in operations.filter_map(|operation| match operation {
        Operation::Changes(changes) => Some(changes),
        _ => None,
    }) {
        for entries in changes {
            entries.retain(|key, _| !matches!(key, Property::Defined(key) if properties.contains(key)));
        }
    }
}

/// The two stores without these properties of an anchor.
fn without_properties_of_an_anchor(mut old: Events, mut new: Events, names: &[&str]) -> (Store, Store) {
    let properties: BTreeSet<Id> = names.iter().map(|name| own_property(&OLD, "codeanchor", name)).collect();
    undefine(&mut old, &properties);
    undefine(&mut new, &properties.iter().map(|id| partner(*id)).collect());
    (old.store(), new.store())
}

#[test]
fn the_key_of_an_anchor_on_a_whole_file_is_made_anew_though_the_store_defines_no_lines() {
    let mut old = Events::of(&OLD);
    anchor_whole_files(&mut old);
    let lines = ["start_line", "end_line"];
    let new = carried(&old.store());
    let (old, new) = without_properties_of_an_anchor(old, new, &lines);
    assert_eq!(faults(&old, &new), [].into());
}

#[test]
fn an_anchor_key_that_was_left_as_it_was_is_a_fault_though_the_store_does_not_define_what_it_is_made_of() {
    let key = own_property(&OLD, "codeanchor", "anchor_key");
    for name in ["repo", "path", "basis_blob", "start_line", "end_line"] {
        let mut new = carried(&OLD);
        for (event, value) in Events::of(&OLD).values(key) {
            *new.values(partner(key)).find(|(id, _)| *id == partner(event)).unwrap().1 = value.clone();
        }
        let (old, new) = without_properties_of_an_anchor(Events::of(&OLD), new, &[name]);
        assert_eq!(faults(&old, &new), [Check::AnchorKeyNotOfItsAnchor].into(), "{name}");
    }
}
