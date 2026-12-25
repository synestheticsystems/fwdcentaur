//! One message of the new store carried otherwise than the rules for its move have it, and one of the old store
//! that no rule says how to carry.

use std::collections::BTreeSet;

use super::event_after;
use crate::carried::{commons, commons_component, entries, own_property, Events, OLD};
use crate::findings::Check;
use crate::kept_pair::{became, faults_after, PairOfFolders};
use crate::store::{Component, Event, Id, Operation, Property, Value};

/// The fixture's message that begins with these words.
fn message(words: &str) -> Id {
    let content = own_property(&OLD, "message", "content");
    let says = |id: &&Id| {
        let state = OLD.records[id].state.as_ref().unwrap();
        state.texts.get(&content).is_some_and(|text| text.starts_with(words))
    };
    *OLD.records.keys().find(says).unwrap()
}

/// One that was never edited and never resolved.
const PLAIN: &str = "Does anyone have the old log?";
/// One that answers another than the first of its thread.
const ANSWER: &str = "And back along the rail.";
const EDITED: &str = "The gauge reads low at dawn";
const RESOLVED: &str = "Which side is the ladder on?";

fn moved(label: &str, name: &str) -> Property {
    Property::Defined(commons(label, name))
}

/// What the event that edited the message, or resolved it, has become.
fn last_event(words: &str) -> Id {
    became(OLD.events_of(&OLD.records[&message(words)]).last().unwrap().id)
}

#[test]
fn an_author_left_under_the_message_s_own_property_is_a_fault() {
    let author = Property::Defined(own_property(&OLD, "message", "author"));
    let found = faults_after(|new| {
        let entries = entries(new.event(became(message(PLAIN))));
        let value = entries.remove(&moved("records.created", "by")).unwrap();
        entries.insert(author, value);
    });
    // The definition of that property is not carried, so the new store does not know it either.
    let expected = [
        Check::KeyNotInCatalog,
        Check::EntryMissing,
        Check::EntryAdded,
        Check::PresentValueMissing,
        Check::PresentValueAdded,
    ];
    assert_eq!(found, expected.into());
}

#[test]
fn the_authors_of_two_messages_exchanged_are_a_fault() {
    let by = moved("records.created", "by");
    let [first, second] = [PLAIN, ANSWER].map(|words| became(message(words)));
    let found = faults_after(|new| {
        let one = entries(new.event(first))[&by].clone();
        let other = entries(new.event(second)).insert(by, one.clone()).unwrap();
        assert_ne!(one, other, "both have one author");
        entries(new.event(first)).insert(by, other);
    });
    assert_eq!(found, [Check::ReferenceDiffers].into());
}

#[test]
fn the_texts_of_two_messages_exchanged_are_a_fault() {
    let edits = |event: &mut Event| {
        event.operations.iter().position(|operation| matches!(operation, Operation::Edits(_))).unwrap()
    };
    let [first, second] = [PLAIN, ANSWER].map(|words| became(message(words)));
    let found = faults_after(|new| {
        let (of_one, of_other) = (edits(new.event(first)), edits(new.event(second)));
        let one = new.event(first).operations[of_one].clone();
        let other = std::mem::replace(&mut new.event(second).operations[of_other], one);
        new.event(first).operations[of_one] = other;
    });
    assert_eq!(found, [Check::TextEditDiffers, Check::PresentTextDiffers].into());
}

#[test]
fn what_a_message_answers_and_its_thread_exchanged_are_a_fault() {
    let [reply_to, thread] = ["reply_to", "thread"].map(|name| moved("messaging.message", name));
    let found = faults_after(|new| {
        let entries = entries(new.event(became(message(ANSWER))));
        let answered = entries[&reply_to].clone();
        let first = entries.insert(thread, answered).unwrap();
        entries.insert(reply_to, first);
    });
    assert_eq!(found, [Check::ReferenceDiffers].into());
}

#[test]
fn a_message_out_of_what_says_it_was_edited_or_resolved_and_one_in_it_for_nothing_are_faults() {
    for (words, label) in [(EDITED, "records.edited"), (RESOLVED, "records.closed")] {
        let component = Component::Defined(commons_component(label));
        let out = faults_after(|new| {
            let is_it = |does: &Operation| matches!(does, Operation::Membership(added) if *added == component);
            let operations = &mut new.event(last_event(words)).operations;
            assert!(operations.iter().any(is_it), "{label}");
            operations.retain(|does| !is_it(does));
        });
        let expected = [Check::MembershipsDiffer, Check::ComponentsDiffer, Check::EditedOrResolvedDiffer];
        assert_eq!(out, &BTreeSet::from(expected) | &[Check::OperationsDiffer].into(), "{label}");
        let into = faults_after(|new| {
            new.event(became(message(PLAIN))).operations.push(Operation::Membership(component));
        });
        assert_eq!(into, expected.into(), "{label}");
    }
}

#[test]
fn a_resolving_with_another_outcome_or_with_none_is_a_fault() {
    let outcome = moved("records.closed", "outcome");
    let found = faults_after(|new| {
        entries(new.event(last_event(RESOLVED))).insert(outcome, Some(Value::Text("withdrawn".to_owned()))).unwrap();
    });
    assert_eq!(found, [Check::ValueDiffers].into());
    let found = faults_after(|new| {
        entries(new.event(last_event(RESOLVED))).remove(&outcome).unwrap();
    });
    assert_eq!(found, [Check::EntryMissing, Check::PresentValueMissing].into());
}

#[test]
fn a_cleared_entry_of_before_a_message_was_edited_is_a_fault_where_it_is_kept() {
    let edited = moved("records.edited", "edited");
    let found = faults_after(|new| {
        assert!(entries(new.event(became(message(EDITED)))).insert(edited, None).is_none());
    });
    // The edit wrote the value that stands at present.
    assert_eq!(found, [Check::EntryAdded].into());
}

/// Changes the old store's events alone. What the new one has for them differs then too, so other checks may fail
/// beside the one asked for.
fn assert_refused(change: impl FnOnce(&mut Events), check: Check) {
    let pair = PairOfFolders::copied();
    pair.change_old(change);
    let found = pair.faults();
    assert!(found.contains(&check), "{check:?}: {found:?}");
}

fn of_a_message(name: &str) -> Property {
    Property::Defined(own_property(&OLD, "message", name))
}

#[test]
fn an_old_message_with_an_editor_or_a_resolver_and_no_time_is_a_fault() {
    let author = OLD.records[&message(PLAIN)].value(of_a_message("author")).cloned();
    for name in ["edited_by", "resolved_by"] {
        let change = |old: &mut Events| {
            entries(old.event(message(PLAIN))).insert(of_a_message(name), author.clone()).unwrap();
        };
        assert_refused(change, Check::NameWithoutTime);
    }
}

#[test]
fn an_old_message_whose_edit_is_taken_back_is_a_fault() {
    let edit = OLD.events_of(&OLD.records[&message(EDITED)]).last().unwrap().id;
    let change = |old: &mut Events| {
        let taken_back = event_after(old, edit, [(of_a_message("edited"), None)].into());
        old.events.push(taken_back);
    };
    assert_refused(change, Check::EditCleared);
}

#[test]
fn an_old_message_that_two_events_edit_or_resolve_first_is_a_fault() {
    for words in [EDITED, RESOLVED] {
        // What the second event of the message does is done once more beside it.
        let second = OLD.events_of(&OLD.records[&message(words)]).last().unwrap();
        let change = |old: &mut Events| old.events.push(Event { id: Id([9; 32]), nonce: [9; 32], ..second.clone() });
        assert_refused(change, Check::FirstTimeTwice);
    }
}

#[test]
fn an_old_message_that_was_resolved_at_a_time_and_is_active_is_a_fault() {
    let resolving = OLD.events_of(&OLD.records[&message(RESOLVED)]).last().unwrap().id;
    let active = Some(Value::Text("active".to_owned()));
    let change = |old: &mut Events| {
        entries(old.event(resolving)).insert(of_a_message("status"), active).unwrap();
    };
    assert_refused(change, Check::ResolvedInAnotherStatus);
}

#[test]
fn an_old_message_in_a_component_besides_its_own_is_a_fault() {
    let task = Component::Defined(OLD.catalog.labelled("task").next().unwrap());
    let change = |old: &mut Events| old.event(message(PLAIN)).operations.push(Operation::Membership(task));
    assert_refused(change, Check::MessageInAnotherComponent);
}
