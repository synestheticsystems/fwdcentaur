use std::collections::BTreeSet;

use yrs::{ReadTxn, StateVector, Transact};

use crate::findings::Check;
use crate::store::{Component, Entries, Event, Id, Operation, Property, TextChange, Value};
use crate::test_stores::carried::{
    carried, entries, faults, faults_after, general, own_property, partner, record, rewrite, Events, OLD,
};

/// The new event that made the record called `name`.
fn creation_of<'a>(new: &'a mut Events, name: &str) -> &'a mut Event {
    let id = partner(record(name));
    new.event(id)
}

fn has(found: &BTreeSet<Check>, check: Check) {
    assert!(found.contains(&check), "{found:?}");
}

#[test]
fn a_task_without_its_membership_in_the_title_is_a_fault() {
    let title = Component::Defined(general("title").0);
    let found = faults_after(|new| {
        let event = creation_of(new, "Sweep the pier");
        event.operations.retain(|operation| !matches!(operation, Operation::Membership(added) if *added == title));
    });
    assert_eq!(found, [Check::MembershipsDiffer, Check::ComponentsDiffer].into());
}

/// Where the first membership of the event stands.
fn first_membership(event: &Event) -> usize {
    event.operations.iter().position(|operation| matches!(operation, Operation::Membership(_))).unwrap()
}

#[test]
fn memberships_in_another_order_among_themselves_are_no_fault() {
    let found = faults_after(|new| {
        let event = creation_of(new, "Sweep the pier");
        let first = first_membership(event);
        event.operations[first..].reverse();
    });
    assert_eq!(found, [].into());
}

#[test]
fn a_membership_that_an_event_adds_twice_is_a_fault() {
    let found = faults_after(|new| {
        let event = creation_of(new, "Sweep the pier");
        let first = event.operations[first_membership(event)].clone();
        event.operations.push(first);
    });
    assert_eq!(found, [Check::MembershipsDiffer].into());
}

#[test]
fn a_component_that_two_others_bring_is_entered_once() {
    // A scope has a title too, so a task that is one besides has two reasons to be in the title.
    let task = record("Sweep the pier");
    let mut old = Events::of(&OLD);
    let scope = Component::Defined(OLD.catalog.labelled("scope").next().unwrap());
    old.event(task).operations.push(Operation::Membership(scope));
    let old = old.store();
    let title = Component::Defined(general("title").0);
    let mut new = carried(&old);
    new.event(partner(task)).operations.retain(|does| !matches!(does, Operation::Membership(id) if *id == title));
    new.event(partner(task)).operations.push(Operation::Membership(title));
    assert_eq!(faults(&old, &new.store()), [].into());
    new.event(partner(task)).operations.push(Operation::Membership(title));
    assert_eq!(faults(&old, &new.store()), [Check::MembershipsDiffer].into());
}

#[test]
fn a_membership_on_the_other_side_of_a_batch_is_a_fault() {
    let found = faults_after(|new| {
        let event = creation_of(new, "Sweep the pier");
        let first = event.operations.remove(first_membership(event));
        event.operations.insert(0, first);
    });
    assert_eq!(found, [Check::OperationsDiffer].into());
}

#[test]
fn operations_in_another_order_are_a_fault() {
    let found = faults_after(|new| creation_of(new, "Sweep the pier").operations.rotate_left(1));
    assert_eq!(found, [Check::OperationsDiffer].into());
}

#[test]
fn a_change_cut_in_two_is_a_fault() {
    let found = faults_after(|new| {
        let event = creation_of(new, "Sweep the pier");
        let Some(Operation::Changes(changes)) = event.operations.first_mut() else { panic!("{event:?}") };
        let (property, value) = changes[0].pop_last().unwrap();
        changes.push(Entries::from([(property, value)]));
    });
    has(&found, Check::OperationsDiffer);
}

#[test]
fn a_released_hold_whose_reason_is_gone_from_its_event_is_a_fault() {
    let hold = own_property(&OLD, "task", "hold");
    let released = OLD.records[&record("Order the brass numbers")].clone();
    let set = OLD
        .events_of(&released)
        .find(|event| event.entries().any(|(property, value)| *property == Property::Defined(hold) && value.is_some()));
    let set = set.unwrap().id;
    let found = faults_after(|new| {
        entries(new.event(partner(set))).remove(&Property::Defined(partner(hold))).unwrap();
    });
    // What stands at present is as it was: the hold was cleared by a later event.
    assert_eq!(found, [Check::EntryMissing].into());
}

#[test]
fn a_status_that_the_old_event_did_not_set_is_a_fault() {
    let status = Property::Defined(partner(own_property(&OLD, "task", "status")));
    let done = OLD.records[&record("Oil the gauge's hinge")].clone();
    let edit = OLD.events_of(&done).find(|event| {
        !event.is_creation() && event.entries().all(|(property, _)| OLD.catalog.name_of(*property) != "task.status")
    });
    let edit = edit.unwrap().id;
    let found = faults_after(|new| {
        entries(new.event(partner(edit))).insert(status, Some(Value::Text("on_hold".to_owned())));
    });
    has(&found, Check::EntryAdded);
}

#[test]
fn a_title_left_under_its_old_key_is_a_fault() {
    let title = Property::Defined(partner(own_property(&OLD, "task", "title")));
    let found = faults_after(|new| {
        let entries = entries(creation_of(new, "Sweep the pier"));
        let value = entries.remove(&Property::Defined(general("title").1)).unwrap();
        entries.insert(title, value);
    });
    let expected = [Check::EntryMissing, Check::EntryAdded, Check::PresentValueMissing, Check::PresentValueAdded];
    assert_eq!(found, expected.into());
}

/// The first edit of a text in an event of the record.
fn an_edit(new: &mut Events, record: Id) -> &mut TextChange {
    let edits = new.events.iter_mut().filter(|event| event.record == record).flat_map(|event| &mut event.operations);
    let mut edits = edits.filter_map(|operation| match operation {
        Operation::Edits(edits) => edits.first_mut(),
        _ => None,
    });
    edits.next().unwrap()
}

#[test]
fn a_text_under_the_key_of_another_is_a_fault() {
    let (what, why) = (general("description").1.to_string(), general("reason").1.to_string());
    let found = faults_after(|new| {
        let edit = an_edit(new, partner(record("Draw and hang the north pier's board")));
        let mut bytes = edit.bytes.clone();
        let place = |key: &str| edit.bytes.windows(key.len()).position(|window| window == key.as_bytes());
        for (from, to) in [(place(&what), &why), (place(&why), &what)] {
            if let Some(at) = from {
                bytes[at..at + to.len()].copy_from_slice(to.as_bytes());
            }
        }
        *edit = TextChange::read(bytes).unwrap();
    });
    assert_eq!(found, [Check::TextEditDiffers, Check::PresentTextDiffers].into());
}

#[test]
fn an_edit_with_another_letter_is_a_fault_though_a_later_one_took_the_text_away() {
    let found = faults_after(|new| {
        let edit = an_edit(new, partner(record("Draw and hang the north pier's board")));
        let mut bytes = edit.bytes.clone();
        let letter = bytes.iter().position(|byte| *byte == b' ').unwrap();
        bytes[letter] = b'_';
        *edit = TextChange::read(bytes).unwrap();
    });
    assert_eq!(found, [Check::TextEditDiffers].into());
}

#[test]
fn an_edit_more_in_a_batch_is_a_fault_though_it_does_nothing() {
    let nothing = yrs::Doc::new().transact().encode_diff_v2(&StateVector::default());
    let nothing = TextChange::read(nothing).unwrap();
    let found = faults_after(|new| {
        let operations = &mut creation_of(new, "Draw and hang the north pier's board").operations;
        let edits = operations.iter_mut().find_map(|operation| match operation {
            Operation::Edits(edits) => Some(edits),
            _ => None,
        });
        edits.unwrap().push(nothing);
    });
    assert_eq!(found, [Check::OperationsDiffer].into());
}

#[test]
fn a_description_written_beside_another_text_is_a_fault() {
    let found = faults_after(|new| {
        let intention = partner(record("A board survives a storm"));
        let edit = an_edit(new, intention);
        let mut bytes = edit.bytes.clone();
        let (key, other) = (general("description").1.to_string(), general("reason").1.to_string());
        let at = bytes.windows(key.len()).position(|window| window == key.as_bytes()).unwrap();
        bytes[at..at + key.len()].copy_from_slice(other.as_bytes());
        *edit = TextChange::read(bytes).unwrap();
    });
    has(&found, Check::TextEditDiffers);
    has(&found, Check::DescriptionDiffers);
}

#[test]
fn an_edit_for_a_description_that_stays_empty_is_a_fault() {
    let found = faults_after(|new| {
        let document = yrs::Doc::with_client_id(5);
        rewrite(&document, "x").unwrap();
        let edit = rewrite(&document, "").unwrap();
        let event = creation_of(new, "The rail is painted");
        event.operations.insert(1, Operation::Edits(vec![edit]));
    });
    has(&found, Check::OperationsDiffer);
}
