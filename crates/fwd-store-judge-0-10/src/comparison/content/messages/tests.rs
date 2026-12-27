use std::collections::BTreeSet;

use crate::findings::Check;
use crate::store::{Component, Entries, Event, Id, Operation, Origin, Property, Value};
use crate::test_stores::carried::{
    carried, commons, entries, faults, faults_after, judged, own_property, partner, Events, OLD,
};

fn of_a_message(name: &str) -> Property {
    Property::Defined(own_property(&OLD, "message", name))
}

/// The messages of the fixture in the order of their ids.
fn messages() -> Vec<Id> {
    let message = Component::Defined(OLD.catalog.labelled("message").next().unwrap());
    OLD.records.iter().filter(|(_, record)| record.components.contains(&message)).map(|(id, _)| *id).collect()
}

fn message_without_an_event_after_its_creation() -> Id {
    messages().into_iter().find(|id| OLD.records[id].events.len() == 1).unwrap()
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
