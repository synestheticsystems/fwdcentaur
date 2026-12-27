//! One thing wrong in what the new store holds beside the partners of the old records, and an old record that no
//! former id could be right for.

use std::collections::BTreeSet;

use serde_json::json;

use super::{event_after, new_component, new_property};
use crate::findings::Check;
use crate::store::{Component, Entries, Event, Id, Operation, Property, Value};
use crate::test_stores::carried::{commons, commons_component, entries, own_property, record, text_written, OLD};
use crate::test_stores::pair_of_folders::{became, faults_after, PairOfFolders, NEW};

const TASK: &str = "Sweep the pier";
/// A task of the other project.
const INLAND: &str = "Carry the spare board inland";
/// A task that was held while it was in progress, by another than who made it.
const HELD: &str = "Nail up the south board";

/// The former id that was added for the old record with this title.
fn former_id(title: &str) -> Id {
    let Property::Defined(former) = new_property("formerid", "former") else { unreachable!() };
    let old = record(title).to_string();
    let says_it = |id: &&Id| NEW.records[id].state.as_ref().unwrap().texts.get(&former) == Some(&old);
    *NEW.records.keys().find(says_it).unwrap()
}

/// The comment that was added for the hold of the task with this title.
fn comment(title: &str) -> Id {
    let (mark, task) = (new_component("migrated"), new_property("message", "task"));
    let on_it = Value::Reference(became(record(title)));
    let mut records = NEW.records.iter().filter(|(_, record)| record.components.contains(&mark));
    *records.find(|(_, record)| record.value(task) == Some(&on_it)).unwrap().0
}

fn text(text: &str) -> Option<Value> {
    Some(Value::Text(text.to_owned()))
}

/// One record more that says what the one that `made` makes does.
fn once_more(made: &Event) -> Event {
    let id = Id([9; 32]);
    Event { id, hash: id, record: id, nonce: id.0, ..made.clone() }
}

/// The checks that do not hold once the added record's text is another.
fn faults_with_text(added: Id, key: Property, text: &str) -> BTreeSet<Check> {
    let Property::Defined(key) = key else { panic!("{key:?} is built in") };
    faults_after(|new| {
        let is_edit = |does: &&mut Operation| matches!(does, Operation::Edits(_));
        let edit = new.event(added).operations.iter_mut().find(is_edit).unwrap();
        *edit = Operation::Edits(vec![text_written(key, text)]);
    })
}

#[test]
fn a_former_id_that_is_gone_or_there_twice_is_a_fault() {
    let former_id = former_id(TASK);
    let found = faults_after(|new| new.events.retain(|event| event.id != former_id));
    assert_eq!(found, [Check::FormerIdMissing].into());
    let found = faults_after(|new| {
        let second = once_more(new.event(former_id));
        new.events.push(second);
    });
    assert_eq!(found, [Check::FormerIdTwice].into());
}

#[test]
fn a_former_id_of_another_project_or_that_leads_to_another_record_is_a_fault() {
    let project = OLD.records[&record(INLAND)].value(Property::Defined(own_property(&OLD, "task", "project")));
    let project = project.and_then(Value::as_reference).unwrap();
    for (name, other) in [("project", project), ("record", record(HELD))] {
        let found = faults_after(|new| {
            let entries = entries(new.event(former_id(TASK)));
            entries.insert(new_property("formerid", name), Some(Value::Reference(became(other)))).unwrap();
        });
        assert_eq!(found, [Check::AddedValueDiffers].into(), "{name}");
    }
}

#[test]
fn a_former_id_that_is_or_begins_as_the_id_of_another_record_of_its_project_is_a_fault() {
    let other = became(record(HELD)).to_string();
    let found = faults_with_text(former_id(TASK), new_property("formerid", "former"), &other);
    let of_nothing = [Check::FormerIdMissing, Check::FormerIdOfNothing, Check::FormerIdBeginsAsAnother];
    assert_eq!(found, &BTreeSet::from(of_nothing) | &[Check::FormerIdNotItsOwn].into());
    let begins_as_it = format!("{}{}", &other[..8], "A".repeat(35));
    let found = faults_with_text(former_id(TASK), new_property("formerid", "former"), &begins_as_it);
    assert_eq!(found, of_nothing.into());
}

#[test]
fn a_comment_of_a_hold_by_another_at_another_time_or_with_another_word_is_a_fault() {
    let maker = Some(Value::Reference(became(record("mira"))));
    for (property, value) in [
        (Property::Defined(commons("records.created", "by")), maker),
        (Property::Defined(commons("records.created", "created")), Some(Value::I64(1798145461629))),
        (new_property("migrated", "migration"), text("another/word")),
        (new_property("message", "context"), Some(Value::Json(json!({ "move": "released" })))),
        (new_property("message", "status"), text("resolved")),
    ] {
        let found = faults_after(|new| {
            let was = entries(new.event(comment(HELD))).insert(property, value.clone());
            assert!(was.is_some_and(|was| was != value), "{property:?}");
        });
        assert_eq!(found, [Check::AddedValueDiffers].into(), "{property:?}");
    }
    assert_eq!(faults_after(|new| new.event(comment(HELD)).timestamp += 1), [Check::AddedAtAnotherTime].into());
}

#[test]
fn a_comment_of_a_hold_that_gives_another_reason_is_a_fault() {
    let content = Property::Defined(commons("messaging.message", "content"));
    let found = faults_with_text(comment(HELD), content, "Wait for the tide to rise.");
    assert_eq!(found, [Check::AddedValueDiffers].into());
}

#[test]
fn a_comment_of_a_hold_out_of_one_of_its_components_is_a_fault() {
    for component in [
        new_component("placement"),
        Component::Defined(commons_component("messaging.message")),
        Component::Defined(commons_component("records.created")),
    ] {
        let found = faults_after(|new| new.take_out(comment(HELD), component));
        let expected = [Check::AddedRecordNotOfItsShape, Check::NotInEveryComponentOfItsKind];
        assert_eq!(found, expected.into(), "{component:?}");
    }
    // Out of either of these it is told from no other message, or is no message.
    let not_a_comment = BTreeSet::from([Check::NotOneCommentOfAHold, Check::NewRecordWithoutPartner]);
    let found = faults_after(|new| new.take_out(comment(HELD), new_component("migrated")));
    assert_eq!(found, not_a_comment);
    let found = faults_after(|new| new.take_out(comment(HELD), new_component("message")));
    assert_eq!(found, &not_a_comment | &[Check::NotInEveryComponentOfItsKind].into());
}

#[test]
fn a_comment_of_a_hold_made_wrong_and_put_right_by_a_second_event_is_a_fault() {
    let status = new_property("message", "status");
    let found = faults_after(|new| {
        let right = entries(new.event(comment(HELD))).insert(status, text("resolved")).unwrap();
        let second = event_after(new, comment(HELD), Entries::from([(status, right)]));
        new.events.push(second);
    });
    assert_eq!(found, [Check::AddedRecordWithSecondEvent, Check::AddedValueDiffers].into());
}

#[test]
fn a_hold_without_its_comment_or_with_two_is_a_fault() {
    let found = faults_after(|new| new.events.retain(|event| event.id != comment(HELD)));
    assert_eq!(found, [Check::NotOneCommentOfAHold].into());
    let found = faults_after(|new| {
        let second = once_more(new.event(comment(HELD)));
        new.events.push(second);
    });
    assert_eq!(found, [Check::NotOneCommentOfAHold].into());
}

#[test]
fn a_held_task_that_is_not_put_on_hold_as_it_must_be_is_a_fault() {
    let held = NEW.events_of(&NEW.records[&became(record(HELD))]).last().unwrap().id;
    let found = faults_after(|new| new.events.retain(|event| event.id != held));
    assert_eq!(found, [Check::NumberOfEventsDiffers].into());
    let found = faults_after(|new| {
        entries(new.event(held)).insert(new_property("task", "status"), text("held")).unwrap();
    });
    assert_eq!(found, [Check::StatusEventDiffers, Check::ValueDiffers].into());
    assert_eq!(faults_after(|new| new.event(held).timestamp += 1), [Check::AddedAtAnotherTime].into());
}

#[test]
fn a_mark_without_its_declaration_is_a_fault() {
    let mark = OLD.catalog.labelled("migrated").next();
    let mut declarations = OLD.catalog.declarations.iter();
    let declaration = became(*declarations.find(|(_, declaration)| declaration.component == mark).unwrap().0);
    let found = faults_after(|new| new.events.retain(|event| event.id != declaration));
    // The old store of the fixture defines the mark, so its definition is carried like any other.
    assert_eq!(found, [Check::OldRecordWithoutPartner, Check::OldEventWithoutPartner].into());
}

#[test]
fn an_old_record_that_names_no_project_or_two_is_a_fault() {
    let pair = PairOfFolders::copied();
    let project = own_property(&OLD, "task", "project");
    pair.change_old(|old| {
        entries(old.event(record(TASK))).insert(Property::Defined(project), None).unwrap();
    });
    pair.change_new(|new| {
        entries(new.event(became(record(TASK)))).insert(new_property("task", "project"), None).unwrap();
    });
    // The former id that was added for it is one that no rule asks for.
    assert_eq!(pair.faults(), [Check::NotOfOneProject, Check::FormerIdOfNothing].into());

    // The repository of the earlier model is placed in a project by two components.
    let pair = PairOfFolders::copied();
    let other = OLD.records[&record(INLAND)].value(Property::Defined(project)).and_then(Value::as_reference).unwrap();
    pair.change_old(|old| {
        *old.values(own_property(&OLD, "repo", "project")).next().unwrap().1 = Some(Value::Reference(other));
    });
    pair.change_new(|new| {
        let project = became(own_property(&OLD, "repo", "project"));
        *new.values(project).next().unwrap().1 = Some(Value::Reference(became(other)));
    });
    // The repository has another id for that, over which the key of its anchor was not made.
    let expected = [Check::NotOfOneProject, Check::FormerIdOfNothing, Check::AnchorKeyNotOfItsAnchor];
    assert_eq!(pair.faults(), expected.into());
}
