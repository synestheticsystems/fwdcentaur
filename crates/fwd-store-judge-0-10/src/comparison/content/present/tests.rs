use std::collections::BTreeSet;

use crate::findings::Check;
use crate::store::{Edit, Id, Property, State, Value, Written};
use crate::test_stores::carried::{carried, faults, general, judged, own_property, partner, record, OLD};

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
