use std::collections::BTreeSet;

use yrs::{ReadTxn, StateVector, Text, Transact};

use crate::findings::Check;
use crate::store::{Edit, Entries, Id, Operation, Property, Record, State, TextChange, Value, Written};
use crate::test_stores::carried::{
    carried, commons, faults, general, judged, own_property, partner, record, Events, OLD,
};

/// The checks that do not hold once the present state of the record called `name` is changed while its
/// events stay as they are.
fn faults_in_state(name: &str, change: impl FnOnce(&mut State)) -> BTreeSet<Check> {
    let mut new = carried(&OLD).store();
    change(new.records.get_mut(&partner(record(name))).unwrap().state.as_mut().unwrap());
    faults(&OLD, &new)
}

const TASK: &str = "Draw and hang the north pier's board";

fn status() -> Property {
    Property::Defined(partner(own_property(&OLD, "task", "status")))
}

#[test]
fn the_states_of_two_records_exchanged_are_a_fault() {
    let mut new = carried(&OLD).store();
    let (first, second) = (partner(record(TASK)), partner(record("Sweep the pier")));
    let state = new.records[&first].state.clone();
    let other = std::mem::replace(&mut new.records.get_mut(&second).unwrap().state, state);
    new.records.get_mut(&first).unwrap().state = other;
    let found = faults(&OLD, &new);
    let expected =
        [Check::HeadsDiffer, Check::ValueDiffers, Check::PresentValueByAnotherEvent, Check::PresentTextDiffers];
    assert!(found.is_superset(&expected.into()), "{found:?}");
}

#[test]
fn a_present_value_that_is_gone_is_a_fault() {
    let found = faults_in_state(TASK, |state| {
        state.values.remove(&status()).unwrap();
    });
    assert_eq!(found, [Check::PresentValueMissing].into());
}

#[test]
fn a_present_value_that_the_old_record_does_not_have_is_a_fault() {
    let found = faults_in_state(TASK, |state| {
        let written = Written { value: Some(Value::Bool(true)), generation: 1, event: Id([1; 32]) };
        state.values.insert(Property::Defined(Id([2; 32])), written);
    });
    assert_eq!(found, [Check::PresentValueAdded].into());
}

#[test]
fn a_present_value_written_by_another_event_is_a_fault() {
    let found = faults_in_state(TASK, |state| state.values.get_mut(&status()).unwrap().generation += 1);
    assert_eq!(found, [Check::PresentValueByAnotherEvent].into());
}

#[test]
fn a_present_value_that_differs_is_a_fault() {
    let found = faults_in_state(TASK, |state| {
        state.values.get_mut(&status()).unwrap().value = Some(Value::Text("on_hold".to_owned()));
    });
    assert_eq!(found, [Check::ValueDiffers].into());
}

#[test]
fn a_present_text_that_differs_is_a_fault() {
    let found = faults_in_state(TASK, |state| state.texts.get_mut(&general("reason").1).unwrap().push('.'));
    assert_eq!(found, [Check::PresentTextDiffers].into());
}

#[test]
fn a_log_of_edits_that_differs_is_a_fault_though_the_texts_are_the_same() {
    assert_eq!(faults_in_state(TASK, |state| state.edit = Edit::default()), [Check::PresentTextDiffers].into());
}

#[test]
fn a_description_whose_log_is_of_another_text_is_a_fault() {
    let other = carried(&OLD).store().records[&partner(record(TASK))].state.clone().unwrap().edit;
    let found = faults_in_state("A board survives a storm", |state| state.edit = other);
    assert_eq!(found, [Check::PresentTextDiffers].into());
}

#[test]
fn the_log_of_another_text_that_is_gone_from_beside_a_description_is_a_fault() {
    let intention = record("A board survives a storm");
    let last = OLD.events_of(&OLD.records[&intention]).last().unwrap().id;
    let mut old = Events::of(&OLD);
    let mut edit = old.event_after(last, Entries::new());
    // By a writer that a description's edits are never by.
    let document = yrs::Doc::with_client_id(77);
    let why = document.get_or_insert_text(own_property(&OLD, "task", "why").to_string().as_str());
    why.push(&mut document.transact_mut(), "It stood");
    let written = document.transact().encode_diff_v2(&StateVector::default());
    edit.operations = vec![Operation::Edits(vec![TextChange::read(written).unwrap()])];
    old.events.push(edit);
    let old = old.store();
    let mut new = carried(&old).store();
    assert_eq!(faults(&old, &new), [].into());
    let state = new.records.get_mut(&partner(intention)).unwrap().state.as_mut().unwrap();
    let of_the_old = &old.records[&intention].state.as_ref().unwrap().edit;
    state.edit = std::mem::take(&mut state.edit).split_by_writers_of(of_the_old).1;
    assert_eq!(faults(&old, &new), [Check::PresentTextDiffers].into());
}

#[test]
fn how_a_resolving_came_out_written_by_another_event_is_a_fault() {
    let outcome = Property::Defined(commons("records.closed", "outcome"));
    let resolved = own_property(&OLD, "message", "resolved");
    let is_resolved = |record: &&Record| record.value(Property::Defined(resolved)).is_some();
    let message = OLD.creation_of(OLD.records.values().find(is_resolved).unwrap()).unwrap().id;
    let mut new = carried(&OLD).store();
    let state = new.records.get_mut(&partner(message)).unwrap().state.as_mut().unwrap();
    state.values.get_mut(&outcome).unwrap().generation += 1;
    assert_eq!(faults(&OLD, &new), [Check::PresentValueByAnotherEvent].into());
}

#[test]
fn a_log_in_other_bytes_is_counted_and_is_no_fault() {
    let count = |new| {
        let (found, counts, _) = judged(&OLD, &new);
        assert_eq!(found, []);
        counts.get("logs of edits that are equal and stand in other bytes").copied().unwrap_or(0)
    };
    let before = count(carried(&OLD).store());
    let mut new = carried(&OLD).store();
    new.records.get_mut(&partner(record(TASK))).unwrap().state.as_mut().unwrap().text_bytes.push(0);
    assert_eq!(count(new), before + 1);
}
