use std::collections::BTreeSet;

use serde_json::json;

use crate::findings::Check;
use crate::sha256;
use crate::store::{Id, Property, Value};
use crate::test_stores::carried::{carried, entries, faults, faults_after, own_property, partner, record, Events, OLD};

/// The checks that do not hold once the value under fwd's `property` in the record's creation event, or in
/// the first event of any record that sets one where no record is named, is changed in the new store.
fn faults_with_value(property: (&str, &str), of: Option<Id>, change: impl Fn(&mut Value)) -> BTreeSet<Check> {
    let key = partner(own_property(&OLD, property.0, property.1));
    faults_after(|new| {
        let mut changed = false;
        for (event, value) in new.values(key) {
            if let (Some(value), true) = (value, !changed && of.is_none_or(|of| partner(of) == event)) {
                let before = value.clone();
                change(value);
                changed = *value != before;
            }
        }
        assert!(changed, "no value under {property:?} was changed");
    })
}

/// The same for the old store, whose new one is as it was made of the fixture.
fn faults_with_old_value(property: (&str, &str), change: impl Fn(&mut Value)) -> BTreeSet<Check> {
    let mut old = Events::of(&OLD);
    let value = old.values(own_property(&OLD, property.0, property.1)).find_map(|(_, value)| value.as_mut());
    change(value.unwrap());
    faults(&old.store(), &carried(&OLD).store())
}

/// The id of a record that is not carried.
fn not_carried() -> Id {
    *OLD.catalog.components.keys().find(|id| !OLD.made_in_a_node(**id)).unwrap()
}

fn text(value: &mut Value) -> &mut String {
    match value {
        Value::Text(text) => text,
        _ => panic!("{value:?} is no text"),
    }
}

fn json(value: &mut Value) -> &mut serde_json::Value {
    match value {
        Value::Json(json) => json,
        _ => panic!("{value:?} is no JSON"),
    }
}

#[test]
fn a_reference_to_another_record_is_a_fault() {
    let other = partner(record("teal"));
    let found = faults_with_value(("task", "created_by"), Some(record("Sweep the pier")), |value| {
        *value = Value::Reference(other);
    });
    assert_eq!(found, [Check::ReferenceDiffers].into());
}

#[test]
fn a_cleared_value_in_the_place_of_one_is_a_fault() {
    let key = partner(own_property(&OLD, "task", "status"));
    let task = partner(record("Sweep the pier"));
    let found = faults_after(|new| *new.values(key).find(|(event, _)| *event == task).unwrap().1 = None);
    assert_eq!(found, [Check::ValueDiffers].into());
}

#[test]
fn an_id_in_json_put_back_to_the_old_one_is_a_fault() {
    let found = faults_with_value(("notification", "target"), None, |value| {
        let members = json(value).as_object_mut().unwrap();
        for member in members.values_mut() {
            let old = OLD.records.keys().find(|id| member.as_str() == Some(&partner(**id).to_string()));
            if let Some(old) = old {
                *member = json!(old.to_string());
            }
        }
    });
    assert_eq!(found, [Check::JsonIdDiffers].into());
}

#[test]
fn json_with_another_member_is_a_fault() {
    let found = faults_with_value(("notification", "target"), None, |value| {
        json(value).as_object_mut().unwrap().insert("more".to_owned(), json!(1));
    });
    assert_eq!(found, [Check::ValueDiffers].into());
}

/// The checks that do not hold where the context of a task was the one and is the other.
fn faults_with_context(was: serde_json::Value, is: serde_json::Value) -> BTreeSet<Check> {
    faults_with_both("Sweep the pier", ("task", "context"), Value::Json(was), Value::Json(is))
}

/// The checks that do not hold where a record was made with one value under fwd's `property` and its partner with
/// another.
fn faults_with_both(name: &str, property: (&str, &str), was: Value, is: Value) -> BTreeSet<Check> {
    let key = own_property(&OLD, property.0, property.1);
    let (mut old, mut new) = (Events::of(&OLD), carried(&OLD));
    entries(old.event(record(name))).insert(Property::Defined(key), Some(was));
    entries(new.event(partner(record(name)))).insert(Property::Defined(partner(key)), Some(is));
    faults(&old.store(), &new.store())
}

#[test]
fn a_json_list_with_an_item_more_or_fewer_is_a_fault() {
    assert_eq!(faults_with_context(json!({ "a": [1, 2] }), json!({ "a": [1, 2] })), [].into());
    for is in [json!({ "a": [1, 2, 3] }), json!({ "a": [1] })] {
        assert!(faults_with_context(json!({ "a": [1, 2] }), is.clone()).contains(&Check::ValueDiffers), "{is}");
    }
}

#[test]
fn another_number_truth_value_or_null_in_json_is_a_fault() {
    for (was, is) in
        [(json!(1), json!(2)), (json!(true), json!(false)), (json!(null), json!(0)), (json!(0), json!(null))]
    {
        let found = faults_with_context(json!({ "a": was }), json!({ "a": is }));
        assert_eq!(found, [Check::ValueDiffers].into(), "{was} {is}");
    }
}

#[test]
fn what_a_principal_serves_is_the_same_to_the_byte_where_it_names_no_record_or_is_no_json() {
    let serves = |was: &str, is: &str| {
        let [was, is] = [was, is].map(|text| Value::Text(text.to_owned()));
        faults_with_both("mira", ("principal", "serves"), was, is)
    };
    let whole = r#"{"project_wide":true}"#;
    assert_eq!(serves(whole, whole), [].into());
    assert_eq!(serves("no JSON", "no JSON"), [].into());
    for (was, is) in
        [(whole, r#"{"project_wide":false}"#), (whole, r#"{"project_wide": true}"#), ("no JSON", "no json")]
    {
        assert_eq!(serves(was, is), [Check::ValueDiffers].into(), "{is}");
    }
}

#[test]
fn an_id_in_the_scopes_that_a_principal_serves_left_as_it_was_is_a_fault() {
    let serves = own_property(&OLD, "principal", "serves");
    let old = OLD.events.iter().flat_map(|event| event.entries());
    let old = old.filter(|(property, value)| **property == Property::Defined(serves) && value.is_some());
    let old = old.last().unwrap().1.clone().unwrap();
    let found = faults_with_value(("principal", "serves"), None, |value| *value = old.clone());
    assert!(found.contains(&Check::JsonIdDiffers), "{found:?}");
}

#[test]
fn scopes_that_a_principal_serves_with_a_key_given_twice_are_not_read_as_json() {
    let scope = record("Pier boards");
    let once = |id: Id| Value::Text(format!(r#"{{"scopes":["{id}"]}}"#));
    let twice = |id: Id| Value::Text(format!(r#"{{"scopes":[],"scopes":["{id}"]}}"#));
    let serves = |was, is| faults_with_both("mira", ("principal", "serves"), was, is);
    assert_eq!(serves(once(scope), once(partner(scope))), [].into());
    assert_eq!(serves(once(scope), twice(partner(scope))), [Check::ValueDiffers].into());
    // An old one is the same to the byte then, like one that is no JSON.
    assert_eq!(serves(twice(scope), twice(scope)), [].into());
    assert_eq!(serves(twice(scope), twice(partner(scope))), [Check::ValueDiffers].into());
}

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
    let found = faults_with_old_value(("codeanchor", "anchor_key"), |value| text(value).push('0'));
    assert_eq!(found, [Check::AnchorKeyNotOfItsAnchor].into());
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

/// The relation of the fixture that names a record the store does not hold, by its property.
const ABSENT: (&str, &str) = ("relation", "to_id");

#[test]
fn a_reference_to_an_absent_record_that_names_another_now_is_a_fault() {
    let found = faults_with_value(ABSENT, None, |value| {
        if value.as_reference().is_some_and(|id| !OLD.records.keys().any(|old| partner(*old) == id)) {
            *value = Value::Reference(Id([3; 32]));
        }
    });
    assert_eq!(found, [Check::ReferenceDiffers].into());
}

#[test]
fn a_former_id_that_leads_elsewhere_is_a_fault() {
    let absent = OLD.events.iter().flat_map(|event| event.entries()).find_map(|(property, value)| {
        let id = value.as_ref()?.as_reference()?;
        (OLD.catalog.name_of(*property) == "relation.to_id" && !OLD.records.contains_key(&id)).then_some(id)
    });
    let absent = absent.unwrap().to_string();
    let formers = OLD
        .records
        .iter()
        .find(|(_, record)| record.state.as_ref().unwrap().texts.values().any(|text| *text == absent));
    let former = *formers.unwrap().0;
    let other = partner(record("Sweep the pier"));
    let found = faults_with_value(("formerid", "record"), Some(former), |value| *value = Value::Reference(other));
    assert_eq!(found, [Check::ReferenceDiffers, Check::FormerIdLeadsElsewhere].into());
}

#[test]
fn a_reference_to_a_record_that_is_not_carried_is_a_fault_though_the_new_store_has_it_as_it_was() {
    let mut old = Events::of(&OLD);
    let mut new = carried(&OLD);
    let (key, not_carried) = (own_property(&OLD, "relation", "from_id"), not_carried());
    let event = old.values(key).next().unwrap().0;
    for (events, key, event) in [(&mut old, key, event), (&mut new, partner(key), partner(event))] {
        *events.values(key).find(|(id, _)| *id == event).unwrap().1 = Some(Value::Reference(not_carried));
    }
    assert_eq!(faults(&old.store(), &new.store()), [Check::NamesARecordNotCarried].into());
}

#[test]
fn the_id_of_a_record_that_is_not_carried_is_a_fault_in_json_too() {
    let mut old = Events::of(&OLD);
    let mut new = carried(&OLD);
    let (key, not_carried) = (own_property(&OLD, "task", "context"), not_carried().to_string());
    let task = record("Sweep the pier");
    for (events, key, event) in [(&mut old, key, task), (&mut new, partner(key), partner(task))] {
        *events.values(key).find(|(id, _)| *id == event).unwrap().1 =
            Some(Value::Json(json!({ "deep": [not_carried] })));
    }
    assert_eq!(faults(&old.store(), &new.store()), [Check::NamesARecordNotCarried].into());
}

#[test]
fn an_old_id_for_the_key_of_a_json_value_is_a_fault() {
    let mut old = Events::of(&OLD);
    let mut new = carried(&OLD);
    let key = own_property(&OLD, "task", "context");
    let task = record("Sweep the pier");
    let value = Some(Value::Json(json!({ task.to_string(): 1 })));
    for (events, key, event) in [(&mut old, key, task), (&mut new, partner(key), partner(task))] {
        *events.values(key).find(|(id, _)| *id == event).unwrap().1 = value.clone();
    }
    assert_eq!(faults(&old.store(), &new.store()), [Check::JsonKeyIsAnId].into());
}

#[test]
fn the_id_of_a_record_that_is_not_carried_is_a_fault_though_the_new_store_has_no_value_in_its_place() {
    let mut old = Events::of(&OLD);
    let mut new = carried(&OLD);
    let key = own_property(&OLD, "relation", "from_id");
    let event = old.values(key).next().unwrap().0;
    *old.values(key).next().unwrap().1 = Some(Value::Reference(not_carried()));
    *new.values(partner(key)).find(|(id, _)| *id == partner(event)).unwrap().1 = None;
    assert_eq!(faults(&old.store(), &new.store()), [Check::ValueDiffers, Check::NamesARecordNotCarried].into());
}
