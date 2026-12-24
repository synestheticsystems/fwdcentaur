use std::collections::BTreeSet;

use crate::carried::{
    added, carried, carried_alone, commons, creation, entries, faults, faults_after, judged, own_property, partner,
    record, text_written, Events, OLD, TABLE, UNMIGRATED,
};
use crate::comparison::{compare, Stage};
use crate::findings::{Check, Findings};
use crate::store::{Component, Entries, Event, Id, Operation, Origin, Property, Value};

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

fn new_component(label: &str) -> Component {
    Component::Defined(partner(OLD.catalog.labelled(label).next().unwrap()))
}

fn new_property(label: &str, name: &str) -> Property {
    Property::Defined(partner(own_property(&OLD, label, name)))
}

fn text(text: &str) -> Option<Value> {
    Some(Value::Text(text.to_owned()))
}

const HELD: &str = "Nail up the south board";

fn comment() -> Id {
    added("comment", record(HELD))
}

#[test]
fn what_the_fixture_gets_besides_has_its_known_counts() {
    let (_, counts, comparison) = judged(&OLD, &carried(&OLD).store());
    for (what, number) in [
        ("former ids: carried", 8),
        ("former ids: added", 171),
        ("new records without a partner: comments of holds", 14),
        ("new events without a partner in carried records: a task put on hold", 9),
    ] {
        assert_eq!(counts.get(what), Some(&number), "{what}");
    }
    assert_eq!(comparison.time_of_additions, Some(1798146263270));
}

#[test]
fn a_store_that_does_not_define_the_mark_gets_its_three_definitions_and_no_other() {
    let new = carried(&UNMIGRATED);
    let (found, counts, _) = judged(&UNMIGRATED, &new.store());
    assert_eq!(found, []);
    assert_eq!(counts["new records without a partner: the definition of the mark"], 3);
    for part in ["component", "property", "declaration"] {
        let id = added(&format!("the mark's {part}"), Id([0; 32]));
        let mut without = carried(&UNMIGRATED);
        without.events.retain(|event| event.id != id);
        assert!(faults(&UNMIGRATED, &without.store()).contains(&Check::MarkNotDefined), "{part}");
        let mut late = carried(&UNMIGRATED);
        late.event(id).timestamp += 1;
        assert_eq!(faults(&UNMIGRATED, &late.store()), [Check::AddedAtAnotherTime].into(), "{part}");
    }
}

#[test]
fn a_second_definition_of_the_mark_is_a_fault_where_the_old_store_has_one() {
    let mark = carried(&UNMIGRATED).events.into_iter().filter(|event| {
        ["component", "property", "declaration"]
            .iter()
            .any(|part| event.id == added(&format!("the mark's {part}"), Id([0; 32])))
    });
    assert_eq!(faults_after(|new| new.events.extend(mark)), [Check::NewRecordWithoutPartner].into());
}

#[test]
fn a_store_that_nothing_was_added_to_passes_as_carried_and_not_as_finished() {
    let new = carried_alone(&OLD).store();
    let found = |stage, new: &_| -> BTreeSet<Check> {
        let mut findings = Findings::default();
        compare(&OLD, new, &TABLE, stage, &mut findings);
        findings.into_parts().0.into_iter().map(|finding| finding.check).collect()
    };
    assert_eq!(found(Stage::Carried, &new), [].into());
    let missing = [Check::FormerIdMissing, Check::NotOneCommentOfAHold, Check::NumberOfEventsDiffers];
    assert_eq!(found(Stage::Finished, &new), missing.into());
    let too_much = found(Stage::Carried, &carried(&OLD).store());
    assert!(too_much.is_superset(&[Check::NewRecordWithoutPartner, Check::NewEventWithoutPartner].into()));
}

#[test]
fn a_notification_that_nobody_was_sent_is_a_fault() {
    let found = faults_after(|new| {
        let mut event = creation(Id([9; 32]));
        event.operations.push(Operation::Membership(new_component("notification")));
        new.events.push(event);
    });
    assert_eq!(found, [Check::NewRecordWithoutPartner].into());
}

// The former ids.

#[test]
fn a_record_that_no_former_id_leads_to_is_a_fault_and_so_is_one_that_two_do() {
    let former_id = added("former id", record(HELD));
    let found = faults_after(|new| new.events.retain(|event| event.id != former_id));
    assert_eq!(found, [Check::FormerIdMissing].into());
    let found = faults_after(|new| {
        let event = Event {
            id: Id([9; 32]),
            hash: Id([9; 32]),
            record: Id([9; 32]),
            nonce: [9; 32],
            ..new.event(former_id).clone()
        };
        new.events.push(event);
    });
    assert_eq!(found, [Check::FormerIdTwice].into());
}

#[test]
fn a_former_id_of_another_project_or_that_leads_to_another_record_is_a_fault() {
    let former_id = added("former id", record(HELD));
    let project = OLD.records[&record("Carry the spare board inland")]
        .value(Property::Defined(own_property(&OLD, "task", "project")))
        .and_then(Value::as_reference);
    for (name, other) in [("project", project.unwrap()), ("record", record("Sweep the pier"))] {
        let found = faults_after(|new| {
            let other = Some(Value::Reference(partner(other)));
            entries(new.event(former_id)).insert(new_property("formerid", name), other).unwrap();
        });
        assert_eq!(found, [Check::AddedValueDiffers].into(), "{name}");
    }
}

/// The checks that do not hold once the former id that was added for a task says `text`.
fn faults_with_former_id(text: &str) -> BTreeSet<Check> {
    let former_id = added("former id", record(HELD));
    let key = partner(own_property(&OLD, "formerid", "former"));
    faults_after(|new| {
        let edit = Operation::Edits(vec![text_written(key, text)]);
        *new.event(former_id).operations.iter_mut().find(|does| matches!(does, Operation::Edits(_))).unwrap() = edit;
    })
}

#[test]
fn a_former_id_of_no_old_record_is_a_fault() {
    let found = faults_with_former_id(&Id([9; 32]).to_string());
    assert_eq!(found, [Check::FormerIdMissing, Check::FormerIdOfNothing].into());
}

#[test]
fn a_former_id_that_is_a_record_s_id_or_leads_to_two_is_a_fault() {
    let of_a_record = faults_with_former_id(&partner(record("Carry the spare board inland")).to_string());
    assert!(of_a_record.contains(&Check::FormerIdNotItsOwn), "{of_a_record:?}");
    let of_two = faults_with_former_id(&record("Carry the spare board inland").to_string());
    assert!(of_two.contains(&Check::FormerIdNotItsOwn), "{of_two:?}");
}

#[test]
fn a_former_id_that_begins_as_the_id_of_another_record_of_its_project_is_a_fault() {
    let begins_as = |id: Id| faults_with_former_id(&format!("{}{}", &id.to_string()[..8], "A".repeat(35)));
    let found = begins_as(partner(record("Sweep the pier")));
    assert!(found.contains(&Check::FormerIdBeginsAsAnother), "{found:?}");
    let of_the_other_project = begins_as(partner(record("Carry the spare board inland")));
    assert!(!of_the_other_project.contains(&Check::FormerIdBeginsAsAnother), "{of_the_other_project:?}");
    let of_the_record_itself = begins_as(partner(record(HELD)));
    assert!(!of_the_record_itself.contains(&Check::FormerIdBeginsAsAnother), "{of_the_record_itself:?}");
}

#[test]
fn an_old_record_that_names_no_project_or_two_is_a_fault() {
    let task = record("Sweep the pier");
    let project = own_property(&OLD, "task", "project");
    let mut old = Events::of(&OLD);
    *old.values(project).find(|(event, _)| *event == task).unwrap().1 = None;
    let found = |old: &Events, new: &Events| faults(&old.store(), &new.store());
    let mut new = carried(&OLD);
    *new.values(partner(project)).find(|(event, _)| *event == partner(task)).unwrap().1 = None;
    assert!(found(&old, &new).contains(&Check::NotOfOneProject));

    // The repository of the earlier model is placed in a project by two components.
    let repository = OLD.catalog.labelled("repo").next().unwrap();
    let id = *OLD.records.iter().find(|(_, it)| it.components.contains(&Component::Defined(repository))).unwrap().0;
    let other = OLD.records[&record("Carry the spare board inland")].value(Property::Defined(project)).cloned();
    let mut old = Events::of(&OLD);
    let key = own_property(&OLD, "repo", "project");
    *old.values(key).find(|(event, _)| OLD.event(*event).unwrap().record == id).unwrap().1 = other;
    assert!(found(&old, &carried(&OLD)).contains(&Check::NotOfOneProject));
}

// The holds.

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
    for component in
        [new_component("placement"), Component::Defined(TABLE.component("records.created").unwrap().new_id.unwrap())]
    {
        let found = faults_after(|new| {
            let is_it = |does: &Operation| matches!(does, Operation::Membership(added) if *added == component);
            new.event(comment()).operations.retain(|does| !is_it(does));
        });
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
