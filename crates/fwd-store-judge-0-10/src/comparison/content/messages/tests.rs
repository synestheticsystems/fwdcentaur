use std::collections::BTreeSet;

use crate::findings::Check;
use crate::store::{Component, Entries, Event, Id, Operation, Origin, Property, Value};
use crate::test_stores::carried::{
    carried, commons, entries, faults, faults_after, judged, own_property, partner, Events, OLD,
};

fn of_a_message(name: &str) -> Property {
    Property::Defined(own_property(&OLD, "message", name))
}

/// The messages of the fixture in the order of their ids, and of those the ones that some event sets
/// `property` of.
fn messages() -> Vec<Id> {
    let message = Component::Defined(OLD.catalog.labelled("message").next().unwrap());
    OLD.records.iter().filter(|(_, record)| record.components.contains(&message)).map(|(id, _)| *id).collect()
}

fn messages_with(property: &str) -> Vec<Id> {
    let property = of_a_message(property);
    messages().into_iter().filter(|id| OLD.records[id].value(property).is_some()).collect()
}

fn message_without_an_event_after_its_creation() -> Id {
    messages().into_iter().find(|id| OLD.records[id].events.len() == 1).unwrap()
}

/// The last event of the message, which is the one that edited it, or resolved it.
fn last_event(message: Id) -> Id {
    OLD.events_of(&OLD.records[&message]).last().unwrap().id
}

fn person() -> Option<Value> {
    OLD.records[&messages()[0]].value(of_a_message("author")).cloned()
}

fn at(time: i64) -> Option<Value> {
    Some(Value::I64(time))
}

fn status(word: &str) -> Option<Value> {
    Some(Value::Text(word.to_owned()))
}

/// Adds an event to the message after `parent` that sets and clears what `changes` says.
fn change(old: &mut Events, message: Id, parent: Id, changes: &[(&str, Option<Value>)]) -> Id {
    let id = Id([u8::try_from(old.events.len() - OLD.events.len()).unwrap() + 1; 32]);
    let generation = old.event(parent).generation();
    let changes: Entries = changes.iter().map(|(name, value)| (of_a_message(name), value.clone())).collect();
    let event = Event {
        id,
        hash: id,
        record: message,
        nonce: id.0,
        origin: Origin::Update,
        parents: vec![(generation, parent)],
        operations: vec![Operation::Changes(vec![changes])],
        ..old.event(parent).clone()
    };
    old.events.push(event);
    id
}

/// What does not hold for an old store and the one it is carried over to by the rules.
fn faults_by_the_rules(old: &Events) -> BTreeSet<Check> {
    let old = old.store();
    faults(&old, &carried(&old).store())
}

#[test]
fn a_message_edited_twice_and_one_resolved_and_made_active_again_are_carried_by_the_rules() {
    let message = message_without_an_event_after_its_creation();
    let mut old = Events::of(&OLD);
    let first = change(&mut old, message, message, &[("edited", at(5)), ("edited_by", person())]);
    // The second editor is not said, which clears the first.
    let second = change(&mut old, message, first, &[("edited", at(6)), ("edited_by", None)]);
    let resolved = [("status", status("resolved")), ("resolved", at(7)), ("resolved_by", person())];
    let resolving = change(&mut old, message, second, &resolved);
    let active = [("status", status("active")), ("resolved", None), ("resolved_by", None)];
    let reopening = change(&mut old, message, resolving, &active);
    assert_eq!(faults_by_the_rules(&old), [].into());

    // The message stays in what it was closed by, whose three values are cleared.
    let old = old.store();
    let new = carried(&old).store();
    let closed = &new.records[&partner(message)];
    for name in ["closed", "by", "outcome"] {
        let written = &closed.state.as_ref().unwrap().values[&Property::Defined(commons("records.closed", name))];
        assert_eq!((&written.value, written.event), (&None, partner(reopening)), "{name}");
    }
    // An event that clears a value which was set once keeps its entry.
    let mut new = carried(&old);
    entries(new.event(partner(reopening))).remove(&Property::Defined(commons("records.closed", "by"))).unwrap();
    let found = faults(&old, &new.store());
    assert_eq!(found, [Check::EntryMissing, Check::ValueDiffers, Check::PresentValueByAnotherEvent].into());
}

#[test]
fn a_message_that_is_edited_and_resolved_as_it_is_made_is_carried_by_the_rules() {
    let message = message_without_an_event_after_its_creation();
    let mut old = Events::of(&OLD);
    let resolved = [("edited", at(5)), ("status", status("resolved")), ("resolved", at(5)), ("resolved_by", person())];
    entries(old.event(message)).extend(resolved.map(|(name, value)| (of_a_message(name), value)));
    assert_eq!(faults_by_the_rules(&old), [].into());
}

#[test]
fn a_value_left_under_its_old_property_is_a_fault() {
    let message = message_without_an_event_after_its_creation();
    let found = faults_after(|new| {
        let entries = entries(new.event(partner(message)));
        let author = entries.remove(&Property::Defined(commons("records.created", "by"))).unwrap();
        entries.insert(Property::Defined(partner(own_property(&OLD, "message", "author"))), author);
    });
    let expected = [Check::EntryMissing, Check::EntryAdded, Check::PresentValueMissing, Check::PresentValueAdded];
    assert_eq!(found, expected.into());
}

#[test]
fn the_authors_and_the_texts_of_two_messages_exchanged_are_faults() {
    let by = Property::Defined(commons("records.created", "by"));
    let author = |id: &Id| OLD.records[id].value(of_a_message("author")).cloned();
    let messages = messages();
    let first = messages[0];
    let second = *messages.iter().find(|id| author(id) != author(&first)).unwrap();
    let found = faults_after(|new| {
        let one = entries(new.event(partner(first)))[&by].clone();
        let other = entries(new.event(partner(second))).insert(by, one).unwrap();
        entries(new.event(partner(first))).insert(by, other);
    });
    assert_eq!(found, [Check::ReferenceDiffers].into());

    let found = faults_after(|new| {
        let edits = |event: &mut Event| {
            event.operations.iter().position(|operation| matches!(operation, Operation::Edits(_))).unwrap()
        };
        let (of_one, of_other) = (edits(new.event(partner(first))), edits(new.event(partner(second))));
        let one = new.event(partner(first)).operations[of_one].clone();
        let other = std::mem::replace(&mut new.event(partner(second)).operations[of_other], one);
        new.event(partner(first)).operations[of_one] = other;
    });
    assert_eq!(found, [Check::TextEditDiffers, Check::PresentTextDiffers].into());
}

#[test]
fn what_a_message_answers_and_its_thread_exchanged_are_a_fault() {
    let message = message_without_an_event_after_its_creation();
    let others: Vec<Id> = messages().into_iter().filter(|id| *id != message).collect();
    let mut old = Events::of(&OLD);
    let answers = [("reply_to", others[0]), ("thread", others[1])];
    entries(old.event(message)).extend(answers.map(|(name, id)| (of_a_message(name), Some(Value::Reference(id)))));
    let old = old.store();
    let mut new = carried(&old);
    let [reply_to, thread] = ["reply_to", "thread"].map(|name| Property::Defined(commons("messaging.message", name)));
    let entries = entries(new.event(partner(message)));
    let answered = entries[&reply_to].clone();
    let thread = entries.insert(thread, answered).unwrap();
    entries.insert(reply_to, thread);
    assert_eq!(faults(&old, &new.store()), [Check::ReferenceDiffers].into());
}

#[test]
fn a_message_out_of_what_says_it_was_edited_or_resolved_is_a_fault_and_so_is_one_in_it_for_nothing() {
    for (time, label) in [("edited", "records.edited"), ("resolved", "records.closed")] {
        let component =
            Component::Defined(crate::test_stores::carried::TABLE.component(label).unwrap().new_id.unwrap());
        let event = last_event(messages_with(time)[0]);
        let out = faults_after(|new| {
            let is_it = |operation: &Operation| matches!(operation, Operation::Membership(id) if *id == component);
            new.event(partner(event)).operations.retain(|operation| !is_it(operation));
        });
        assert_eq!(out, [Check::MembershipsDiffer, Check::OperationsDiffer, Check::ComponentsDiffer].into(), "{label}");
        let into = faults_after(|new| {
            let message = partner(message_without_an_event_after_its_creation());
            new.event(message).operations.push(Operation::Membership(component));
        });
        assert_eq!(into, [Check::MembershipsDiffer, Check::ComponentsDiffer].into(), "{label}");
    }
}

#[test]
fn a_resolving_that_came_to_something_else_or_to_nothing_said_is_a_fault() {
    let outcome = Property::Defined(commons("records.closed", "outcome"));
    let event = partner(last_event(messages_with("resolved")[0]));
    let found = faults_after(|new| {
        entries(new.event(event)).insert(outcome, status("withdrawn")).unwrap();
    });
    assert_eq!(found, [Check::ValueDiffers].into());
    let found = faults_after(|new| {
        entries(new.event(event)).remove(&outcome).unwrap();
    });
    assert_eq!(found, [Check::EntryMissing, Check::PresentValueMissing].into());
}

#[test]
fn a_cleared_entry_that_says_a_message_was_never_edited_is_a_fault_where_it_is_kept() {
    let edited = Property::Defined(commons("records.edited", "edited"));
    let message = partner(message_without_an_event_after_its_creation());
    let found = faults_after(|new| {
        entries(new.event(message)).insert(edited, None);
    });
    assert_eq!(found, [Check::EntryAdded, Check::PresentValueAdded].into());
}

#[test]
fn an_editor_or_a_resolver_with_no_time_is_a_fault_whatever_became_of_it() {
    for name in ["edited_by", "resolved_by"] {
        let message = message_without_an_event_after_its_creation();
        let mut old = Events::of(&OLD);
        change(&mut old, message, message, &[(name, person())]);
        assert!(faults_by_the_rules(&old).contains(&Check::NameWithoutTime), "{name}");
    }
}

#[test]
fn an_edit_that_is_taken_back_is_a_fault_whatever_became_of_it() {
    let message = message_without_an_event_after_its_creation();
    let mut old = Events::of(&OLD);
    let edit = change(&mut old, message, message, &[("edited", at(5))]);
    change(&mut old, message, edit, &[("edited", None)]);
    assert_eq!(faults_by_the_rules(&old), [Check::EditCleared].into());
}

#[test]
fn a_message_that_two_events_edit_or_resolve_first_is_a_fault_whatever_became_of_it() {
    let resolved = [("status", status("resolved")), ("resolved", at(5))];
    for changes in [&[("edited", at(5))][..], &resolved] {
        let message = message_without_an_event_after_its_creation();
        let mut old = Events::of(&OLD);
        for _ in 0..2 {
            change(&mut old, message, message, changes);
        }
        // Which of the two has the present value hangs on their ids, which are others in the new store.
        assert!(faults_by_the_rules(&old).contains(&Check::FirstTimeTwice));
    }
}

#[test]
fn a_message_resolved_at_a_time_and_active_is_a_fault_whatever_became_of_it() {
    let message = message_without_an_event_after_its_creation();
    let mut old = Events::of(&OLD);
    change(&mut old, message, message, &[("resolved", at(5))]);
    assert_eq!(faults_by_the_rules(&old), [Check::ResolvedInAnotherStatus].into());
}

#[test]
fn a_message_resolved_by_its_status_alone_is_carried_so_and_listed() {
    let message = message_without_an_event_after_its_creation();
    let mut old = Events::of(&OLD);
    change(&mut old, message, message, &[("status", status("resolved"))]);
    let old = old.store();
    let (found, _, comparison) = judged(&old, &carried(&old).store());
    assert_eq!((found, comparison.carried_as_it_is.resolved_at_no_time), (vec![], vec![message]));
}

#[test]
fn a_message_in_a_component_besides_its_own_is_a_fault_whatever_became_of_it() {
    let task = OLD.catalog.labelled("task").next().unwrap();
    let mut old = Events::of(&OLD);
    let message = message_without_an_event_after_its_creation();
    old.event(message).operations.push(Operation::Membership(Component::Defined(task)));
    assert_eq!(faults_by_the_rules(&old), [Check::MessageInAnotherComponent].into());
}
