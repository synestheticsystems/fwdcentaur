//! Components that come with a value.

use old::{Clock, ModelId};

use super::*;
use crate::carry::translation::plan::{ComesWith, Constant, Moved, NewDefinition};

const EDITED: u8 = 1;
const EDITOR: u8 = 2;
const CLOSED: u8 = 3;
const CLOSER: u8 = 4;
const OUTCOME: u8 = 5;
/// The components that come with an edit and with a closing.
const EDIT: u8 = 11;
const CLOSING: u8 = 12;

/// A store of notes. That a note was edited, and by whom, goes to a component of its own, and so does
/// that it was closed, which its status says too.
struct Store {
    made: Made,
    plan: Plan,
    note: ModelId,
    status: old::PropertyId,
    edited: old::PropertyId,
    editor: old::PropertyId,
    closed: old::PropertyId,
    closer: old::PropertyId,
}

fn a_store() -> Store {
    let mut made = Made::with_a_root();
    let (note, status) = made.component("note", "status");
    let [edited, closed] = ["edited", "closed"].map(|name| made.property(note, name, "lww", "i64"));
    let [editor, closer] = ["editor", "closer"].map(|name| made.property(note, name, "lww", "string"));
    let mut plan = root_aside(made.root);
    let to = [(edited, EDITED), (editor, EDITOR), (closed, CLOSED), (closer, CLOSER)];
    plan.moved = to.map(|(from, to)| (id_of(from), Moved::To(NewDefinition::Of(new_id(to))))).into();
    let edit = ComesWith {
        component: NewDefinition::Of(new_id(EDIT)),
        value: id_of(edited),
        beside: vec![id_of(editor)],
        constant: None,
        can_be_cleared: false,
        only_where: None,
    };
    let outcome = Constant { property: NewDefinition::Of(new_id(OUTCOME)), value: Value::String("done".into()) };
    let closing = ComesWith {
        component: NewDefinition::Of(new_id(CLOSING)),
        value: id_of(closed),
        beside: vec![id_of(closer)],
        constant: Some(outcome),
        can_be_cleared: true,
        only_where: Some((id_of(status), old::Value::String("closed".into()))),
    };
    plan.comes_with = vec![edit, closing];
    Store { made, plan, note, status, edited, editor, closed, closer }
}

fn at(time: i64) -> Option<old::Value> {
    Some(old::Value::I64(time))
}

/// The change that sets these properties of the new store, each by its number.
fn writes<const N: usize>(entries: [(u8, Option<Value>); N]) -> proto::Operation {
    sets(entries.map(|(property, value)| (PropertyId::EntityId(new_id(property)), value)))
}

fn new_time(time: i64) -> Option<Value> {
    Some(Value::I64(time))
}

#[test]
fn a_record_without_the_values_is_in_no_component_that_comes_with_them() {
    let Store { mut made, plan, note, status, edited, editor, closed, closer } = a_store();
    let nothing = [(edited, None), (editor, None), (closed, None), (closer, None)];
    let record = made.record(&[note], &[nothing.as_slice(), &[(status, string("open"))]].concat());
    let again = made.update(record, &[], &[(closed, None), (status, string("open"))]);
    let translation = carried(&made, &plan);
    let open = sets([(translation.property(status), new_string("open"))]);
    assert_eq!(translation.event(&record).operations().0, [open.clone(), translation.adds(note)]);
    assert_eq!(translation.event(&again).operations().0, [open]);
    let counted = [(edited, 1), (editor, 1), (closed, 2), (closer, 1)];
    assert_eq!(translation.met.cleared_before_a_value, counted.into());
}

/// Nothing of them is written, so that nothing can stand by an id.
#[test]
fn two_entries_that_clear_what_never_was_and_do_not_know_of_each_other_are_no_tie() {
    let Store { mut made, plan, note, status, closed, .. } = a_store();
    let word = made.property(note, "word", "lww", "string");
    let record = made.record(&[note], &[]);
    let creation = made.head(&record);
    for (property, value) in [(status, "open"), (word, "a")] {
        made.update_after(creation.clone(), record, &[], &[(closed, None), (property, string(value))]);
    }
    let met = carried(&made, &plan).met;
    assert_eq!((met.ties, met.settled_ties), (vec![], 0));
    assert_eq!(met.cleared_before_a_value, [(closed, 2)].into());
}

#[test]
fn values_given_by_the_creation_event_bring_their_components_last_and_in_the_order_of_the_plan() {
    let Store { mut made, mut plan, note, status, edited, editor, closed, closer } = a_store();
    let (other, _) = made.component("other", "word");
    plan.brings = [(component_id(note), vec![NewDefinition::Of(new_id(20))])].into();
    let values = [(status, string("closed")), (closed, at(7)), (closer, string("b")), (edited, at(5)), (editor, None)];
    let record = made.record(&[note, other], &values);
    let translation = carried(&made, &plan);
    let written = sets([
        (translation.property(status), new_string("closed")),
        (PropertyId::EntityId(new_id(EDITED)), new_time(5)),
        (PropertyId::EntityId(new_id(EDITOR)), None),
        (PropertyId::EntityId(new_id(CLOSED)), new_time(7)),
        (PropertyId::EntityId(new_id(CLOSER)), new_string("b")),
        (PropertyId::EntityId(new_id(OUTCOME)), new_string("done")),
    ]);
    let (note, other) = (translation.adds(note), translation.adds(other));
    let expected = [written, note, adds(new_id(20)), other, adds(new_id(EDIT)), adds(new_id(CLOSING))];
    assert_eq!(translation.event(&record).operations().0, expected);
    assert!(translation.met.cleared_before_a_value.is_empty());
}

#[test]
fn from_the_first_value_on_every_write_of_it_is_carried_with_its_constant() {
    let Store { mut made, plan, note, status, closed, closer, .. } = a_store();
    let record = made.record(&[note], &[(closed, None), (closer, None)]);
    let mut update =
        |closing, by, now: &str| made.update(record, &[], &[(closed, closing), (closer, by), (status, string(now))]);
    let events = [
        update(at(1), string("a"), "closed"),
        update(at(2), string("b"), "closed"),
        update(None, None, "open"),
        update(at(4), None, "closed"),
    ];
    let by_whom = made.update(record, &[], &[(closer, string("c"))]);
    let translation = carried(&made, &plan);
    let written = |time: Option<i64>, by: Option<Value>, now| {
        let closing = [(CLOSED, time.map(Value::I64)), (CLOSER, by), (OUTCOME, time.and(new_string("done")))];
        let closing = closing.map(|(property, value)| (PropertyId::EntityId(new_id(property)), value));
        let [time, by, outcome] = closing;
        sets([time, by, outcome, (translation.property(status), new_string(now))])
    };
    let expected = [
        vec![written(Some(1), new_string("a"), "closed"), adds(new_id(CLOSING))],
        vec![written(Some(2), new_string("b"), "closed")],
        vec![written(None, None, "open")],
        vec![written(Some(4), None, "closed")],
    ];
    let creation = translation.event(&record).operations();
    assert_eq!(creation.0, [translation.adds(note)], "a change of which nothing is left is left out");
    for (event, expected) in events.iter().zip(expected) {
        assert_eq!(translation.event(event).operations().0, expected);
    }
    assert_eq!(translation.event(&by_whom).operations().0, [writes([(CLOSER, new_string("c"))])]);
    assert_eq!(translation.met.cleared_before_a_value, [(closed, 1), (closer, 1)].into());
}

#[test]
fn an_event_that_only_clears_what_never_was_is_refused() {
    let Store { mut made, plan, note, edited, .. } = a_store();
    let record = made.record(&[note], &[]);
    let clearing = made.update(record, &[], &[(edited, None)]);
    assert_refused!(refusal(&made, &plan), clearing, CannotCarry::NothingLeft);
}

#[test]
fn a_name_beside_a_value_that_is_not_there_yet_is_refused() {
    let Store { mut made, plan, note, edited, editor, .. } = a_store();
    let record = made.record(&[note], &[(editor, string("a"))]);
    let is_refused = |made: &Made| {
        assert_refused!(refusal(made, &plan), record,
            CannotCarry::NoValueToSayMoreOf { property, value } if (*property, *value) == (editor, edited));
    };
    is_refused(&made);
    made.update(record, &[], &[(edited, at(1))]);
    is_refused(&made);
}

#[test]
fn a_value_that_must_stay_and_is_cleared_is_refused() {
    let Store { mut made, plan, note, edited, editor, .. } = a_store();
    let record = made.record(&[note], &[(edited, at(1)), (editor, string("a"))]);
    made.update(record, &[], &[(editor, None)]);
    carried(&made, &plan);
    let clearing = made.update(record, &[], &[(edited, None)]);
    assert_refused!(refusal(&made, &plan), clearing, CannotCarry::ValueCleared { property } if *property == edited);
}

#[test]
fn a_write_that_neither_follows_the_first_value_nor_comes_before_it_is_refused() {
    // Beside the first value, another that gives one, one that clears it and one that sets what says more of
    // it. Each is of a later generation than the first, which does not say that it comes after.
    for (beside, name) in [(at(2), None), (None, None), (None, string("a"))] {
        let Store { mut made, plan, note, status, edited, editor, .. } = a_store();
        let record = made.record(&[note], &[]);
        let creation = Clock(vec![(1, record)]);
        let first = made.update_after(creation.clone(), record, &[], &[(edited, at(1))]);
        let between = made.update_after(creation, record, &[], &[(status, string("open"))]);
        let written = if name.is_some() { (editor, name) } else { (edited, beside) };
        let later = made.update_after(Clock(vec![(2, between)]), record, &[], std::slice::from_ref(&written));
        assert_refused!(refusal(&made, &plan), later,
            CannotCarry::BesideTheFirstValue { property, first: of } if (*property, *of) == (written.0, first));
    }

    // Nor does an earlier generation say that it comes before.
    let Store { mut made, plan, note, status, edited, .. } = a_store();
    let record = made.record(&[note], &[]);
    let between = made.update(record, &[], &[(status, string("open"))]);
    let first = made.update_after(Clock(vec![(2, between)]), record, &[], &[(edited, at(1))]);
    let clearing = made.update_after(Clock(vec![(1, record)]), record, &[], &[(edited, None)]);
    assert_refused!(refusal(&made, &plan), clearing,
        CannotCarry::BesideTheFirstValue { property, first: of } if (*property, *of) == (edited, first));
}

#[test]
fn a_value_beside_a_condition_that_does_not_hold_is_refused_and_the_other_way_round_is_listed() {
    let Store { mut made, plan, note, status, closed, .. } = a_store();
    let missing = made.record(&[note], &[(status, string("closed")), (closed, None)]);
    let translation = carried(&made, &plan);
    assert_eq!(translation.met.missing_values, [MissingValue { record: missing, property: closed }]);
    let expected = [sets([(translation.property(status), new_string("closed"))]), translation.adds(note)];
    assert_eq!(translation.event(&missing).operations().0, expected);

    let record = made.record(&[note], &[(status, string("closed")), (closed, at(1))]);
    assert_eq!(carried(&made, &plan).met.missing_values.len(), 1);
    made.update(record, &[], &[(status, string("open"))]);
    let refused = refusal(&made, &plan);
    assert_eq!((refused.record, refused.event), (record, None));
    assert!(
        matches!(refused.refusal, CannotCarry::ValueWithoutItsCondition { property, other } if (property, other) == (closed, status)),
        "{refused}"
    );
}

#[test]
fn a_constant_where_another_property_of_the_record_goes_is_refused() {
    let Store { mut made, mut plan, note, status, closed, .. } = a_store();
    plan.moved.insert(id_of(status), Moved::To(NewDefinition::Of(new_id(OUTCOME))));
    let record = made.record(&[note], &[(status, string("closed")), (closed, at(1))]);
    assert_refused!(refusal(&made, &plan), record, CannotCarry::TwoPropertiesBecomeOne { new, .. }
        if *new == PropertyId::EntityId(new_id(OUTCOME)));
}

#[test]
fn a_component_and_a_constant_in_the_place_of_old_ones_are_waited_for() {
    let Store { mut made, plan, note, status, closed, .. } = a_store();
    let (closing, _) = made.component("closing", "word");
    let (_, outcome) = made.component("other", "outcome");
    let record = made.record(&[note], &[(status, string("closed")), (closed, at(1))]);
    let with = |component, constant| {
        let mut plan = Plan { moved: plan.moved.clone(), ..root_aside(made.root) };
        let constant = Constant { property: constant, value: Value::String("done".into()) };
        plan.comes_with =
            vec![ComesWith { component, constant: Some(constant), ..self::a_store().plan.comes_with.remove(1) }];
        plan
    };
    let (its_own, another) = (|old| NewDefinition::InPlaceOf(old), |byte| NewDefinition::Of(new_id(byte)));
    let component = with(its_own(component_id(closing)), another(OUTCOME));
    let constant = with(another(CLOSING), its_own(id_of(outcome)));
    for plan in [&component, &constant] {
        let translation = Translation::of(&turned(&made), plan).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(translation.record_ids, carried(&made, plan).record_ids);
    }
    let last = |plan| carried(&made, plan).event(&record).operations().0.last().cloned();
    assert_eq!(last(&component), Some(carried(&made, &component).adds(closing)));
    let translation = carried(&made, &constant);
    let written = sets([
        (translation.property(status), new_string("closed")),
        (PropertyId::EntityId(new_id(CLOSED)), new_time(1)),
        (translation.property(outcome), new_string("done")),
    ]);
    assert_eq!(translation.event(&record).operations().0[0], written);
}
