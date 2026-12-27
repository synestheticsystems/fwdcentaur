use yrs::{ReadTxn, Text, Transact};

use crate::findings::Check;
use crate::store::{Component, Entries, Event, Id, Operation, Origin, Property, Store, TextChange, Value};
use crate::test_stores::carried::{
    added, carried, commons, commons_component, creation, entries, faults, faults_after, judged, new_component,
    new_property, own_property, partner, record, text_written, Events, OLD,
};

/// Adds an event that sets `changes` on the new record `of`, after its creation.
fn second_event(new: &mut Events, of: Id, changes: Entries) {
    let id = Id([9; 32]);
    let event = Event {
        record: of,
        origin: Origin::Update,
        parents: vec![(1, of)],
        operations: vec![Operation::Changes(vec![changes])],
        ..creation(id)
    };
    new.events.push(event);
}

fn text(text: &str) -> Option<Value> {
    Some(Value::Text(text.to_owned()))
}

const HELD: &str = "Nail up the south board";

fn comment() -> Id {
    added("comment", record(HELD))
}

#[test]
fn a_comment_of_a_hold_by_another_at_another_time_or_with_another_word_is_a_fault() {
    let other = partner(record("teal"));
    let maker = partner(record("mira"));
    let by = Property::Defined(commons("records.created", "by"));
    let created = Property::Defined(commons("records.created", "created"));
    let values: [(Property, Option<Value>); 7] = [
        (by, Some(Value::Reference(maker))),
        (created, Some(Value::I64(1))),
        (new_property("migrated", "migration"), text("d282/quotations")),
        (new_property("message", "status"), text("resolved")),
        (new_property("message", "context"), Some(Value::Json(serde_json::json!({ "move": "released" })))),
        (new_property("message", "scope"), Some(Value::Reference(other))),
        (Property::Defined(commons("messaging.message", "reply_to")), Some(Value::Reference(other))),
    ];
    for (property, value) in values {
        let found = faults_after(|new| {
            assert_ne!(entries(new.event(comment())).insert(property, value.clone()), Some(value));
        });
        assert_eq!(found, [Check::AddedValueDiffers].into(), "{property:?}");
    }
    let found = faults_after(|new| {
        entries(new.event(comment())).remove(&new_property("message", "anchor")).unwrap();
    });
    assert_eq!(found, [Check::AddedValueDiffers].into(), "a value that is not said to be none");
    assert_eq!(faults_after(|new| new.event(comment()).timestamp += 1), [Check::AddedAtAnotherTime].into());
}

#[test]
fn a_comment_of_a_hold_that_gives_another_reason_is_a_fault() {
    let found = faults_after(|new| {
        let edit = Operation::Edits(vec![text_written(commons("messaging.message", "content"), "Wait.")]);
        *new.event(comment()).operations.iter_mut().find(|does| matches!(does, Operation::Edits(_))).unwrap() = edit;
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
fn a_comment_of_a_hold_made_wrong_and_put_right_by_a_second_event_is_a_fault() {
    let status = new_property("message", "status");
    let found = faults_after(|new| {
        let right = entries(new.event(comment())).insert(status, text("resolved")).unwrap();
        second_event(new, comment(), Entries::from([(status, right)]));
    });
    assert_eq!(found, [Check::AddedRecordWithSecondEvent, Check::AddedValueDiffers].into());
}

#[test]
fn a_comment_of_a_hold_out_of_one_of_its_components_or_in_another_shape_is_a_fault() {
    for component in [new_component("placement"), Component::Defined(commons_component("records.created"))] {
        let found = faults_after(|new| new.take_out(comment(), component));
        assert_eq!(found, [Check::AddedRecordNotOfItsShape].into(), "{component:?}");
    }
    let found = faults_after(|new| new.event(comment()).operations.rotate_left(1));
    assert_eq!(found, [Check::AddedRecordNotOfItsShape].into());
}

#[test]
fn a_hold_without_its_comment_or_with_two_is_a_fault_and_so_is_a_comment_of_no_hold() {
    let found = faults_after(|new| new.events.retain(|event| event.id != comment()));
    assert_eq!(found, [Check::NotOneCommentOfAHold].into());
    let task = new_property("message", "task");
    let on = |title| {
        faults_after(|new| {
            let mut second = new.event(comment()).clone();
            (second.id, second.hash, second.record, second.nonce) = (Id([9; 32]), Id([9; 32]), Id([9; 32]), [9; 32]);
            entries(&mut second).insert(task, Some(Value::Reference(partner(record(title)))));
            new.events.push(second);
        })
    };
    assert_eq!(on(HELD), [Check::NotOneCommentOfAHold].into());
    // The hold of this one was released.
    assert_eq!(on("Order the brass numbers"), [Check::CommentOfNoHold].into());
}

#[test]
fn a_task_held_while_it_was_done_that_is_put_on_hold_is_a_fault() {
    let task = partner(record("Oil the gauge's hinge"));
    let last = carried(&OLD).store().records[&task].state.as_ref().unwrap().head.clone();
    let found = faults_after(|new| {
        second_event(new, task, Entries::from([(new_property("task", "status"), text("on_hold"))]));
        new.event(Id([9; 32])).parents = last;
    });
    let expected = [
        Check::NumberOfEventsDiffers,
        Check::NewEventWithoutPartner,
        Check::HeadsDiffer,
        Check::ValueDiffers,
        Check::PresentValueByAnotherEvent,
    ];
    assert_eq!(found, expected.into());
}

#[test]
fn a_held_task_that_was_open_and_is_not_put_on_hold_is_a_fault() {
    let status = added("status", record(HELD));
    let found = faults_after(|new| new.events.retain(|event| event.id != status));
    assert_eq!(found, [Check::NumberOfEventsDiffers].into());
}

#[test]
fn a_task_put_on_hold_by_an_event_that_does_more_or_at_another_time_is_a_fault() {
    let status = added("status", record(HELD));
    let assignee = new_property("task", "assignee");
    let found = faults_after(|new| {
        entries(new.event(status)).insert(assignee, None);
    });
    assert!(found.contains(&Check::StatusEventDiffers), "{found:?}");
    let word = faults_after(|new| {
        entries(new.event(status)).insert(new_property("task", "status"), text("held"));
    });
    assert_eq!(word, [Check::StatusEventDiffers, Check::ValueDiffers].into());
    assert_eq!(faults_after(|new| new.event(status).timestamp += 1), [Check::AddedAtAnotherTime].into());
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
