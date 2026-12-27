use ankurah::proto::Membership;

use super::*;
use crate::carry::c8df01cc::shapes::{Id32, Value as Old};
use crate::carry::change::entries_of;
use crate::carry::translation::Present;
use crate::fwd::added::tests::form;
use crate::testing::converted::{Converted, FIXTURE, UNMARKED};
use crate::testing::fixture::{self, ToldHold};
use crate::testing::made_store::{id, string, MadeStore};

/// The two folders whose stores are converted, each with its conversion and what its README tells.
fn told() -> [(&'static Converted, Vec<ToldHold>); 2] {
    [(&*FIXTURE, fixture::holds_told_of("migrated")), (&*UNMARKED, fixture::holds_told_of("unmarked"))]
}

/// The component of the mark, and its property, wherever the definitions came from.
fn mark(converted: &Converted) -> (ComponentId, PropertyId) {
    match &converted.conversion.added.definitions[..] {
        [] => (converted.own("migrated"), converted.own_property("migrated", "migration")),
        [component, property, _] => {
            (ComponentId::EntityId(component.entity_id), PropertyId::EntityId(property.entity_id))
        }
        other => panic!("{other:?}"),
    }
}

/// The project of `task` in the former store.
fn project_of(converted: &Converted, task: &Id32) -> EntityId {
    let own = crate::fwd::former::own::Own::of(&converted.old.catalog).unwrap();
    let property = crate::carry::c8df01cc::shapes::PropertyId::EntityId(own.property("task", "project").unwrap());
    let Some(Old::EntityId(project)) = converted.old.record(task).unwrap().value(&property) else { panic!("{task}") };
    converted.new_id(project)
}

#[test]
fn the_comment_of_each_hold_says_what_the_readme_tells_and_nothing_else() {
    for (converted, mut told) in told() {
        // Those that ended have none: there is one for each that stands.
        told.sort_by_key(|hold| hold.time);
        let comments = &converted.conversion.added.in_order;
        assert_eq!(comments.len(), told.len());
        let own = |name| converted.own_property("message", name);
        let commons = PropertyId::EntityId;
        let string = |string: &str| Some(Value::String(string.into()));
        let (marked, migration) = mark(converted);
        for (comment, hold) in comments.iter().zip(told) {
            let written: Vec<_> = comment.operations().backend_operations("lww").map(entries_of).collect();
            let expected = [
                (converted.own_property("placement", "project"), Some(Value::Ref(project_of(converted, &hold.task)))),
                (commons(property::<Created>("created")), Some(Value::I64(hold.time as i64))),
                (commons(property::<Created>("by")), Some(Value::Ref(converted.new_id(&hold.author)))),
                (commons(property::<Message>("reply_to")), None),
                (commons(property::<Message>("thread")), None),
                (own("task"), Some(Value::Ref(converted.new_id(&hold.task)))),
                (own("priority"), string("next")),
                (own("status"), string("active")),
                (own("context"), Some(Value::Json(serde_json::from_str(r#"{"move":"held"}"#).unwrap()))),
                (own("anchor"), None),
                (own("scope"), None),
                (own("decision"), None),
                (migration, string("ankurah-0.10/hold-reason")),
            ];
            assert_eq!(written, [BTreeMap::from(expected)], "{}", hold.task);
            assert_eq!(comment.timestamp(), hold.time);
            let present = Present::of([comment]);
            assert_eq!(present.text(&commons(property::<Message>("content"))), Some(hold.reason));
            let components = [
                converted.own("message"),
                converted.own("placement"),
                ComponentId::EntityId(component::<Message>()),
                ComponentId::EntityId(component::<Created>()),
                marked,
            ];
            assert_eq!(comment.operations().memberships().count(), 5);
            assert_eq!(present.components, components.into());
        }
    }
}

/// So that whatever reads a message reads the comment as well.
#[test]
fn the_comment_of_a_hold_has_the_form_of_a_message_that_was_never_edited_or_resolved_but_for_the_mark() {
    let of_a_message = FIXTURE.own("message");
    let messages = FIXTURE.conversion.translation.records.iter();
    let messages = messages.filter(|record| record.present().components.contains(&of_a_message));
    let never_changed = messages.filter(|record| record.present().components.len() == 4);
    let forms: Vec<_> = never_changed.map(|record| form(&record.events[0].new)).collect();
    assert!(!forms.is_empty());
    let (marked, migration) = mark(&FIXTURE);
    for comment in &FIXTURE.conversion.added.in_order {
        let mut comment = form(comment);
        assert_eq!(comment.operations.pop(), Some(None), "one membership more, the mark's");
        assert!(comment.components.remove(&marked));
        assert!(comment.values.remove(&migration).is_some());
        for message in &forms {
            assert_eq!((&comment.operations, &comment.components), (&message.operations, &message.components));
            assert_eq!(comment.texts, message.texts);
            assert!(comment.values.keys().eq(message.values.keys()));
            // One that is cleared in either is of no kind that shows.
            let kinds = comment.values.values().zip(message.values.values());
            assert!(kinds.into_iter().all(|(one, other)| one.is_none() || other.is_none() || one == other));
        }
    }
}

#[test]
fn a_task_that_was_open_or_in_progress_gets_the_status_on_hold_after_its_last_event_and_no_other_does() {
    for (converted, told) in told() {
        let status = converted.own_property("task", "status");
        let applies = told.iter().filter(|hold| ["open", "in_progress"].contains(&hold.status.as_str()));
        let applies: Vec<EntityId> = applies.map(|hold| converted.new_id(&hold.task)).collect();
        let added = &converted.conversion.added.on_carried;
        assert!(added.len() < told.len(), "one of each");
        assert_eq!(added.keys().copied().collect::<Vec<_>>(), {
            let mut applies = applies;
            applies.sort();
            applies
        });
        for (task, event) in added {
            let record = converted.conversion.translation.records.iter().find(|record| record.new == *task).unwrap();
            let last = &record.events.last().unwrap().new;
            assert_eq!(event.parent.ids().collect::<Vec<_>>(), [&last.id()]);
            let operations = &event.operations().0;
            assert_eq!(operations.len(), 1, "{operations:?}");
            let written: Vec<_> = event.operations().backend_operations("lww").map(entries_of).collect();
            assert_eq!(written, [BTreeMap::from([(status, Some(Value::String("on_hold".into())))])]);
            assert!(!event.operations().memberships().any(|Membership::Add(_)| true));
        }
    }
}

#[test]
fn the_comment_names_an_assignee_who_is_no_record_by_the_id_that_the_task_has() {
    let mut store = MadeStore::new();
    let nobody = Id32([3; 32]);
    let task = store.task(&[("task.hold", string("Wait for tar.")), ("task.assignee", id(nobody))]);
    let conversion = store.converted();
    let task = conversion.translation.record_ids[&task];
    let comments = conversion.added.in_order.iter().map(|comment| Present::of([comment]));
    let mut of_the_task = comments.filter(|comment| comment.values.values().any(|value| *value == Value::Ref(task)));
    let by = PropertyId::EntityId(property::<Created>("by"));
    let expected = Value::Ref(EntityId::from_bytes(nobody.0));
    assert_eq!(of_the_task.next().unwrap().value(&by), Some(&expected));
}

/// Such a store need not define what a task is.
#[test]
fn a_store_in_which_nobody_made_a_task_is_converted_and_no_task_gets_a_status() {
    let mut store = MadeStore::new();
    store.take_out_component("task");
    assert!(store.converted().added.on_carried.is_empty());
}
