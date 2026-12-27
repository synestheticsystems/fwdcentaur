use yrs::{ReadTxn, Text, Transact};

use crate::findings::Check;
use crate::store::{Component, Entries, Event, Id, Operation, Property, Store, TextChange, Value};
use crate::test_stores::carried::{
    added, carried, commons, entries, faults, faults_after, judged, new_property, own_property, partner, record,
    Events, OLD,
};

fn text(text: &str) -> Option<Value> {
    Some(Value::Text(text.to_owned()))
}

const HELD: &str = "Nail up the south board";

fn comment() -> Id {
    added("comment", record(HELD))
}

#[test]
fn a_comment_of_a_hold_that_names_what_it_is_not_on_or_does_not_say_that_it_is_on_none_is_a_fault() {
    let other = partner(record("teal"));
    for property in [new_property("message", "scope"), Property::Defined(commons("messaging.message", "reply_to"))] {
        let found = faults_after(|new| {
            let was = entries(new.event(comment())).insert(property, Some(Value::Reference(other)));
            assert_eq!(was, Some(None));
        });
        assert_eq!(found, [Check::AddedValueDiffers].into(), "{property:?}");
    }
    let found = faults_after(|new| {
        entries(new.event(comment())).remove(&new_property("message", "anchor")).unwrap();
    });
    assert_eq!(found, [Check::AddedValueDiffers].into());
}

/// The old store with an empty reason for the hold.
fn held_for_no_reason() -> Store {
    let hold = own_property(&OLD, "task", "hold");
    let mut old = Events::of(&OLD);
    let held = OLD.records[&record(HELD)].state.as_ref().unwrap().values[&Property::Defined(hold)].event;
    *old.values(hold).find(|(event, _)| *event == held).unwrap().1 = text("");
    old.store()
}

#[test]
fn a_hold_for_no_reason_gets_a_comment_that_says_nothing() {
    let old = held_for_no_reason();
    assert_eq!(faults(&old, &carried(&old).store()), [].into());
}

#[test]
fn a_comment_of_a_hold_for_no_reason_whose_edit_cannot_be_made_is_a_fault() {
    let old = held_for_no_reason();
    let content = commons("messaging.message", "content").to_string();
    // The second edit of a text whose first is nowhere.
    let document = yrs::Doc::with_client_id(9);
    let place = document.get_or_insert_text(content.as_str());
    place.push(&mut document.transact_mut(), "said by nobody");
    let before = document.transact().state_vector();
    place.push(&mut document.transact_mut(), " at all");
    let edit = TextChange::read(document.transact().encode_diff_v2(&before)).unwrap();
    let mut new = carried(&old).store();
    let event = new.events.iter_mut().find(|event| event.id == comment()).unwrap();
    *event.operations.iter_mut().find(|does| matches!(does, Operation::Edits(_))).unwrap() =
        Operation::Edits(vec![edit]);
    assert_eq!(faults(&old, &new), [Check::AddedValueDiffers].into());
}

#[test]
fn a_hold_with_nobody_to_say_why_is_a_fault_of_the_old_task() {
    let task = record(HELD);
    let events: Vec<Id> = OLD.events_of(&OLD.records[&task]).map(|event| event.id).collect();
    // By nobody at all, and by one that the store does not hold.
    for maker in [None, Some(Value::Reference(Id([3; 32])))] {
        let (mut old, mut new) = (Events::of(&OLD), carried(&OLD));
        for (name, value) in [("assignee", None), ("created_by", maker)] {
            let key = own_property(&OLD, "task", name);
            for (_, was) in old.values(key).filter(|(event, _)| events.contains(event)) {
                *was = value.clone();
            }
            for (_, was) in new.values(partner(key)).filter(|(id, _)| events.iter().any(|event| partner(*event) == *id))
            {
                *was = value.clone();
            }
        }
        let found = judged(&old.store(), &new.store()).0;
        let found: Vec<_> = found.iter().map(|finding| (finding.check, finding.old, finding.new)).collect();
        assert_eq!(found, [(Check::HoldOfNobody, Some(task), None)]);
    }
}

#[test]
fn a_hold_whose_task_names_a_record_that_is_no_principal_is_a_fault_of_the_old_task() {
    let task = record(HELD);
    let of_the_task = |name| OLD.records[&task].value(Property::Defined(own_property(&OLD, "task", name))).cloned();
    let (project, maker) = (of_the_task("project"), of_the_task("created_by"));
    let principals = Component::Defined(OLD.catalog.labelled("principal").next().unwrap());
    let maker_is_a = &OLD.records[&maker.as_ref().and_then(Value::as_reference).unwrap()].components;
    assert!(project.is_some() && maker_is_a.contains(&principals));
    // Whoever made a task that somebody has is not taken in the place of an assignee who is no principal.
    for (assignee, maker, who) in [(&project, &maker, "the assignee"), (&None, &project, "the maker")] {
        let mut old = Events::of(&OLD);
        for (name, value) in [("assignee", assignee), ("created_by", maker)] {
            let entries = old.values(own_property(&OLD, "task", name));
            for (_, was) in entries.filter(|(event, _)| OLD.event(*event).unwrap().record == task) {
                *was = value.clone();
            }
        }
        let old = old.store();
        let present = |name| old.records[&task].value(Property::Defined(own_property(&old, "task", name)));
        assert_eq!((present("assignee"), present("created_by")), (assignee.as_ref(), maker.as_ref()));
        // The comment is by the project, as the task has it.
        let found = judged(&old, &carried(&old).store()).0;
        let found: Vec<_> = found.iter().map(|finding| (finding.check, finding.old, finding.new)).collect();
        assert_eq!(found, [(Check::HoldOfNobody, Some(task), None)], "{who}");
    }
}

#[test]
fn a_comment_of_a_hold_whose_event_does_the_same_in_another_order_is_a_fault() {
    let found = faults_after(|new| new.event(comment()).operations.rotate_left(1));
    assert_eq!(found, [Check::AddedRecordNotOfItsShape].into());
}

#[test]
fn a_comment_that_says_why_a_task_was_held_on_one_whose_hold_was_released_is_a_fault() {
    let released = partner(record("Order the brass numbers"));
    let found = faults_after(|new| {
        let id = Id([9; 32]);
        let mut second = Event { id, hash: id, record: id, nonce: id.0, ..new.event(comment()).clone() };
        entries(&mut second).insert(new_property("message", "task"), Some(Value::Reference(released)));
        new.events.push(second);
    });
    assert_eq!(found, [Check::CommentOfNoHold].into());
}

#[test]
fn a_task_put_on_hold_by_an_event_that_does_more_is_a_fault() {
    let found = faults_after(|new| {
        entries(new.event(added("status", record(HELD)))).insert(new_property("task", "assignee"), None);
    });
    assert!(found.contains(&Check::StatusEventDiffers), "{found:?}");
}

#[test]
fn a_task_is_put_on_hold_after_both_events_that_stood_last() {
    // One more event beside the last of a held task, so that two stand last.
    let task = record(HELD);
    let mut old = Events::of(&OLD);
    let last = OLD.events_of(&OLD.records[&task]).last().unwrap().clone();
    let updated = Property::Defined(own_property(&OLD, "task", "updated"));
    old.events.push(Event {
        id: Id([9; 32]),
        hash: Id([9; 32]),
        nonce: [9; 32],
        operations: vec![Operation::Changes(vec![Entries::from([(updated, None)])])],
        ..last
    });
    let old = old.store();
    assert_eq!(old.records[&task].state.as_ref().unwrap().head.len(), 2);
    let status = added("status", task);
    let mut new = carried(&old);
    assert_eq!(new.event(status).parents.len(), 2);
    let found = faults(&old, &new.store());
    assert!(!found.contains(&Check::StatusEventDiffers), "{found:?}");
    new.event(status).parents.pop();
    assert!(faults(&old, &new.store()).contains(&Check::StatusEventDiffers));
}
