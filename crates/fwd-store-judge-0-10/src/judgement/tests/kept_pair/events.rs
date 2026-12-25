//! One thing wrong in the events of the new store, with every id, state and row that follows from it.

use serde_json::json;

use super::event_after;
use crate::carried::{
    commons_component, creation, entries, general, own_property, record, rewrite, Events, OLD, TABLE,
};
use crate::findings::Check;
use crate::kept_pair::{became, faults_after};
use crate::store::{Component, Entries, Event, Id, Operation, Property, TextChange, Value};

/// A task that has many events, and one that has its creation event alone.
const EDITED: &str = "Draw and hang the north pier's board";
const UNTOUCHED: &str = "Sweep the pier";

/// What the later events of the task that was edited most have become, one after another.
fn updates() -> Vec<Id> {
    let task = &OLD.records[&record(EDITED)];
    OLD.events_of(task).filter(|event| !event.is_creation()).map(|event| became(event.id)).collect()
}

/// What one of fwd's own properties that did not move has become.
fn new_property(label: &str, name: &str) -> Property {
    Property::Defined(became(own_property(&OLD, label, name)))
}

/// The first value that an event of the new store sets under the property and that `is_it` says yes to.
fn value(new: &mut Events, property: Property, is_it: impl Fn(&Value) -> bool) -> &mut Value {
    let Property::Defined(id) = property else { panic!("{property:?} is built in") };
    new.values(id).filter_map(|(_, value)| value.as_mut()).find(|value| is_it(value)).unwrap()
}

/// The edit that the record's first event with one makes.
fn edit(new: &mut Events, record: Id) -> &mut TextChange {
    let operations = new.events.iter_mut().filter(|event| event.record == record).flat_map(|e| &mut e.operations);
    let mut edits = operations.filter_map(|operation| match operation {
        Operation::Edits(edits) => edits.first_mut(),
        _ => None,
    });
    edits.next().unwrap()
}

/// The same edit with each of the pairs in `exchanged` in the other's place, all of one length.
fn replaced(edit: &TextChange, exchanged: &[(&str, &str)]) -> TextChange {
    let mut bytes = edit.bytes.clone();
    let mut any = false;
    for (from, to) in exchanged {
        assert_eq!(from.len(), to.len());
        if let Some(at) = edit.bytes.windows(from.len()).position(|window| window == from.as_bytes()) {
            bytes[at..at + to.len()].copy_from_slice(to.as_bytes());
            any = true;
        }
    }
    assert!(any, "the edit has none of {exchanged:?}");
    TextChange::read(bytes).unwrap()
}

#[test]
fn an_event_at_another_time_is_a_fault() {
    for event in [updates()[1], became(record(UNTOUCHED))] {
        assert_eq!(faults_after(|new| new.event(event).timestamp += 1), [Check::TimestampsDiffer].into());
    }
}

#[test]
fn an_event_that_is_gone_is_a_fault() {
    let last = *updates().last().unwrap();
    let gone = faults_after(|new| new.events.retain(|event| event.id != last));
    let expected = [Check::NumberOfEventsDiffers, Check::OldEventWithoutPartner, Check::HeadsDiffer];
    assert!(gone.is_superset(&expected.into()), "{gone:?}");
}

#[test]
fn an_event_that_does_not_follow_the_one_it_followed_is_a_fault() {
    let updates = updates();
    let task = became(record(EDITED));
    let found = faults_after(|new| new.event(updates[1]).parents = vec![(1, task)]);
    assert!(found.contains(&Check::ParentsNotPartners), "{found:?}");
}

#[test]
fn two_events_with_one_nonce_are_a_fault() {
    let updates = updates();
    let found = faults_after(|new| {
        let nonce = new.event(updates[0]).nonce;
        new.event(updates[1]).nonce = nonce;
    });
    let expected = [Check::NewNonceShared, Check::OldEventWithoutPartner, Check::NewEventWithoutPartner];
    assert!(found.is_superset(&expected.into()), "{found:?}");
}

#[test]
fn a_record_that_is_gone_is_a_fault() {
    let task = became(record(UNTOUCHED));
    let found = faults_after(|new| new.events.retain(|event| event.record != task));
    assert!(found.is_superset(&[Check::OldRecordWithoutPartner, Check::OldEventWithoutPartner].into()), "{found:?}");
}

#[test]
fn a_notification_that_nobody_was_sent_is_a_fault() {
    let notification = became(OLD.catalog.labelled("notification").next().unwrap());
    let found = faults_after(|new| {
        let mut event = creation(Id([9; 32]));
        event.operations.push(Operation::Membership(Component::Defined(notification)));
        new.events.push(event);
    });
    assert_eq!(found, [Check::NewRecordWithoutPartner].into());
}

#[test]
fn an_undone_session_record_that_the_new_store_holds_is_a_fault() {
    let undone = own_property(&OLD, "sessionconversation", "undone");
    let session = OLD.catalog.labelled("sessionconversation").next().unwrap();
    let mut records = OLD.records.values().filter(|record| record.value(Property::Defined(undone)).is_some());
    let made = OLD.creation_of(records.next().unwrap()).unwrap();
    let found = faults_after(|new| {
        let mut event = creation(Id([9; 32]));
        (event.nonce, event.timestamp) = (made.nonce, made.timestamp);
        event.operations.push(Operation::Membership(Component::Defined(became(session))));
        new.events.push(event);
    });
    assert!(found.contains(&Check::LeftRecordWithPartner), "{found:?}");
}

#[test]
fn a_reference_to_another_record_is_a_fault() {
    let project = new_property("task", "project");
    let teal = became(record("teal"));
    let found = faults_after(|new| {
        entries(new.event(became(record(UNTOUCHED)))).insert(project, Some(Value::Reference(teal))).unwrap();
    });
    assert_eq!(found, [Check::ReferenceDiffers].into());
}

#[test]
fn an_id_in_json_put_back_to_the_old_one_is_a_fault() {
    let task = record(EDITED);
    let now = json!(became(task).to_string());
    let names_it = |value: &Value| {
        let Value::Json(target) = value else { return false };
        target.as_object().unwrap().values().any(|member| *member == now)
    };
    let found = faults_after(|new| {
        let Value::Json(target) = value(new, new_property("notification", "target"), names_it) else { panic!() };
        *target.as_object_mut().unwrap().values_mut().find(|member| **member == now).unwrap() = json!(task.to_string());
    });
    assert_eq!(found, [Check::JsonIdDiffers].into());
}

#[test]
fn the_scopes_that_an_agent_serves_put_back_to_the_old_ones_are_a_fault() {
    let old = own_property(&OLD, "principal", "serves");
    let ids = |value: &Value| value.as_text().is_some_and(|text| text.contains('"'));
    let mut serves =
        OLD.events.iter().flat_map(|event| event.entries()).filter(|(key, _)| **key == Property::Defined(old));
    let before = serves.find_map(|(_, value)| value.clone().filter(ids)).unwrap();
    let found = faults_after(|new| *value(new, new_property("principal", "serves"), ids) = before);
    assert_eq!(found, [Check::JsonIdDiffers].into());
}

#[test]
fn an_anchor_key_over_the_old_repository_is_a_fault() {
    let (key, anchor) = (own_property(&OLD, "codeanchor", "anchor_key"), record("tides.txt"));
    let old = OLD.records[&anchor].value(Property::Defined(key)).unwrap();
    let written = |event: &&Event| event.entries().any(|(_, value)| value.as_ref() == Some(old));
    let event = became(OLD.events_of(&OLD.records[&anchor]).find(written).unwrap().id);
    let found = faults_after(|new| {
        entries(new.event(event)).insert(new_property("codeanchor", "anchor_key"), Some(old.clone())).unwrap();
    });
    assert_eq!(found, [Check::AnchorKeyNotOfItsAnchor].into());
}

#[test]
fn a_task_without_its_membership_in_the_title_is_a_fault() {
    let title = Component::Defined(general("title").0);
    let found = faults_after(|new| {
        let operations = &mut new.event(became(record(UNTOUCHED))).operations;
        operations.retain(|does| !matches!(does, Operation::Membership(component) if *component == title));
    });
    assert_eq!(found, [Check::MembershipsDiffer, Check::ComponentsDiffer].into());
}

#[test]
fn a_title_put_under_another_task_is_a_fault() {
    let title = Property::Defined(general("title").1);
    let [one, other] = [EDITED, UNTOUCHED].map(|name| became(record(name)));
    let found = faults_after(|new| {
        let first = entries(new.event(one))[&title].clone();
        let second = entries(new.event(other)).insert(title, first).unwrap();
        entries(new.event(one)).insert(title, second);
    });
    assert_eq!(found, [Check::ValueDiffers].into());
}

#[test]
fn a_text_under_the_key_of_another_is_a_fault() {
    let [what, why] = ["description", "reason"].map(|name| general(name).1.to_string());
    let found = faults_after(|new| {
        let edit = edit(new, became(record(EDITED)));
        *edit = replaced(edit, &[(&what, &why), (&why, &what)]);
    });
    assert_eq!(found, [Check::TextEditDiffers, Check::PresentTextDiffers].into());
}

#[test]
fn a_description_that_says_something_else_is_a_fault() {
    let found = faults_after(|new| {
        let document = yrs::Doc::with_client_id(5);
        *edit(new, became(record("A board survives a storm"))) = rewrite(&document, "Another text.").unwrap();
    });
    assert_eq!(found, [Check::DescriptionDiffers, Check::PresentTextDiffers].into());
}

#[test]
fn the_reason_of_a_released_hold_taken_out_of_its_event_is_a_fault() {
    let hold = own_property(&OLD, "task", "hold");
    let sets = |event: &&Event| event.entries().any(|(key, value)| *key == Property::Defined(hold) && value.is_some());
    let set = became(OLD.events_of(&OLD.records[&record("Order the brass numbers")]).find(sets).unwrap().id);
    let found = faults_after(|new| {
        entries(new.event(set)).remove(&new_property("task", "hold")).unwrap();
    });
    // What stands at present is as it was: a later event cleared the hold.
    assert_eq!(found, [Check::EntryMissing].into());
}

#[test]
fn a_task_that_was_done_put_on_hold_by_an_event_more_is_a_fault() {
    let last = became(OLD.events_of(&OLD.records[&record("Oil the gauge's hinge")]).last().unwrap().id);
    let on_hold = Some(Value::Text("on_hold".to_owned()));
    let found = faults_after(|new| {
        let held = event_after(new, last, [(new_property("task", "status"), on_hold)].into());
        new.events.push(held);
    });
    let expected = [
        Check::NumberOfEventsDiffers,
        Check::NewEventWithoutPartner,
        Check::ValueDiffers,
        Check::HeadsDiffer,
        Check::PresentValueByAnotherEvent,
    ];
    assert_eq!(found, expected.into());
}

#[test]
fn operations_in_another_order_are_a_fault() {
    let found = faults_after(|new| new.event(became(record(UNTOUCHED))).operations.rotate_left(1));
    assert_eq!(found, [Check::OperationsDiffer].into());
}

#[test]
fn a_component_that_fwd_writes_and_the_new_catalog_lacks_is_a_fault() {
    let quotation = commons_component("text.quotation");
    let found = faults_after(|new| new.events.retain(|event| event.record != quotation));
    let expected = [Check::DefinitionMissing, Check::ComponentNotInCatalog];
    assert!(found.is_superset(&expected.into()), "{found:?}");
}

#[test]
fn a_definition_of_the_commons_put_right_by_a_second_event_is_a_fault() {
    let quotation = commons_component("text.quotation");
    let found = faults_after(|new| {
        let second = event_after(new, quotation, Entries::new());
        new.events.push(second);
    });
    assert_eq!(found, [Check::AddedRecordWithSecondEvent].into());
}

#[test]
fn a_kind_of_edge_that_became_a_record_of_the_new_store_is_a_fault() {
    let edge = TABLE.lines().iter().find(|line| line.name == "serves").unwrap();
    let made = OLD.event(edge.old_id).unwrap();
    let found = faults_after(|new| {
        let mut event = creation(Id([9; 32]));
        (event.nonce, event.timestamp) = (made.nonce, made.timestamp);
        event.operations.push(Operation::Membership(Component::Defined(commons_component("text.quotation"))));
        new.events.push(event);
    });
    assert!(found.contains(&Check::LeftRecordWithPartner), "{found:?}");
}
