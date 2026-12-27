//! Strings that become texts.

use old::{Clock, ModelId};

use super::*;
use crate::carry::c8df01cc::made::{add, batch as old_batch, change, set};
use crate::carry::change::WrittenText;
use crate::carry::translation::plan::{Moved, NewDefinition};

const TEXT: u8 = 1;

/// A store with a component whose `description` becomes a text and whose `word` stays, and its plan.
struct Store {
    made: Made,
    plan: Plan,
    kind: ModelId,
    description: old::PropertyId,
    word: old::PropertyId,
}

fn a_store() -> Store {
    let mut made = Made::with_a_root();
    let (kind, description) = made.component("kind", "description");
    let word = made.property(kind, "word", "lww", "string");
    let mut plan = root_aside(made.root);
    plan.moved = [(id_of(description), Moved::ToText(NewDefinition::Of(new_id(TEXT))))].into();
    Store { made, plan, kind, description, word }
}

/// The batches that write `strings` one after the other into the texts of one record; none for a string
/// that changes nothing.
fn written<const N: usize>(strings: [&str; N]) -> [Option<proto::Operation>; N] {
    let mut text = WrittenText::default();
    let property = PropertyId::EntityId(new_id(TEXT));
    strings.map(|string| text.replace(&property, string).map(|change| batch("yrs", vec![change])))
}

#[test]
fn each_write_of_the_string_becomes_a_change_of_the_text_in_its_place() {
    let Store { mut made, plan, kind, description, word } = a_store();
    let record = made.record(&[kind], &[(description, string("first")), (word, string("w"))]);
    let mut update = |value: Option<old::Value>| made.update(record, &[], &[(description, value)]);
    let events = [
        update(string("second")),
        update(string("second")),
        update(string("")),
        update(string("fourth")),
        update(None),
    ];
    let translation = carried(&made, &plan);
    let [first, changes @ ..] = written(["first", "second", "second", "", "fourth", ""]);
    let beside = sets([(translation.property(word), new_string("w"))]);
    let creation = [beside, first.unwrap(), translation.adds(kind)];
    assert_eq!(translation.event(&record).operations().0, creation, "after the batch that the string left");
    for (event, change) in events.iter().zip(changes) {
        assert_eq!(translation.event(event).operations().0, [change.unwrap()], "in the place of a batch left empty");
    }
}

#[test]
fn an_empty_string_where_there_is_no_text_writes_nothing() {
    let Store { mut made, plan, kind, description, word } = a_store();
    let from_the_start = made.record(&[kind], &[(description, string(""))]);
    let cleared = made.record(&[kind], &[(description, None)]);
    let emptied = made.record(&[kind], &[(description, string("a"))]);
    made.update(emptied, &[], &[(description, string(""))]);
    let again = made.update(emptied, &[], &[(description, string("")), (word, string("w"))]);
    let translation = carried(&made, &plan);
    let member = [translation.adds(kind)];
    assert_eq!(translation.event(&from_the_start).operations().0, member);
    assert_eq!(translation.event(&cleared).operations().0, member);
    let word = sets([(translation.property(word), new_string("w"))]);
    assert_eq!(translation.event(&again).operations().0, [word]);
}

#[test]
fn an_event_that_only_empties_an_empty_text_is_refused() {
    let Store { mut made, plan, kind, description, .. } = a_store();
    let record = made.record(&[kind], &[]);
    let emptying = made.update(record, &[], &[(description, string(""))]);
    assert_refused!(refusal(&made, &plan), emptying, CannotCarry::NothingLeft);
}

#[test]
fn the_text_of_one_among_several_changes_comes_after_the_whole_batch() {
    let Store { mut made, plan, kind, description, word } = a_store();
    let values = |text| [(word, string(text))];
    let changes = vec![change(&values("a")), change(&[(description, string("text"))]), change(&values("b"))];
    let record = made.record_of(vec![old_batch("lww", changes), set(&values("c")), add(kind)]);
    let translation = carried(&made, &plan);
    let word = |text| last_writer_wins(&[(translation.property(word), new_string(text))].into()).unwrap();
    let [text] = written(["text"]);
    let expected = [
        batch("lww", vec![word("a"), word("b")]),
        text.unwrap(),
        batch("lww", vec![word("c")]),
        translation.adds(kind),
    ];
    assert_eq!(translation.event(&record).operations().0, expected);
}

#[test]
fn two_events_that_set_the_string_without_knowing_of_each_other_are_refused() {
    let Store { mut made, plan, kind, description, word } = a_store();
    let record = made.record(&[kind], &[]);
    let creation = Clock(vec![(1, record)]);
    let set = |text| [(description, string(text))];
    let one = made.update_after(creation.clone(), record, &[], &set("one"));
    let other = made.update_after(creation.clone(), record, &[], &set("other"));
    let refused = refusal(&made, &plan);
    let (earlier, later) = if refused.event == Some(other) { (one, other) } else { (other, one) };
    assert_refused!(refused, later, CannotCarry::StringsOnTwoBranches(id) if *id == earlier);

    // Nor where one is of a later generation, which as a string would stand.
    let Store { mut made, plan: _, kind, description: _, word: _ } = a_store();
    assert_eq!(record, made.record(&[kind], &[]), "the same store so far");
    let one = made.update_after(creation.clone(), record, &[], &set("one"));
    let between = made.update_after(creation, record, &[], &[(word, string("w"))]);
    let later = made.update_after(Clock(vec![(2, between)]), record, &[], &set("later"));
    assert_refused!(refusal(&made, &plan), later, CannotCarry::StringsOnTwoBranches(id) if *id == one);
}

#[test]
fn the_string_set_after_two_branches_are_joined_follows_both() {
    let Store { mut made, plan, kind, description, word } = a_store();
    let record = made.record(&[kind], &[(description, string("first"))]);
    let creation = Clock(vec![(1, record)]);
    made.update_after(creation.clone(), record, &[], &[(description, string("second"))]);
    made.update_after(creation, record, &[], &[(word, string("w"))]);
    let joining = made.update(record, &[], &[(description, string("third"))]);
    let [_, _, third] = written(["first", "second", "third"]);
    assert_eq!(carried(&made, &plan).event(&joining).operations().0, [third.unwrap()]);
}

#[test]
fn an_event_that_sets_the_string_twice_is_refused() {
    let Store { mut made, plan, kind, description, .. } = a_store();
    let set = |text| set(&[(description, string(text))]);
    let record = made.record_of(vec![set("a"), set("b"), add(kind)]);
    assert_refused!(refusal(&made, &plan), record, CannotCarry::StringSetTwice);
}

#[test]
fn an_event_that_sets_the_string_and_changes_a_text_is_refused() {
    let Store { mut made, plan, kind, description, .. } = a_store();
    let words = made.property(kind, "words", "yrs", "string");
    let set = set(&[(description, string("a"))]);
    let record = made.record_of(vec![old_batch("yrs", vec![text(words, "b")]), set, add(kind)]);
    assert_refused!(refusal(&made, &plan), record, CannotCarry::StringBesideText);
}

#[test]
fn a_value_that_is_no_string_is_refused_where_a_text_is_to_be() {
    let mut made = Made::with_a_root();
    let (kind, _) = made.component("kind", "word");
    let count = made.property(kind, "count", "lww", "i64");
    let record = made.record(&[kind], &[(count, Some(old::Value::I64(1)))]);
    let mut plan = root_aside(made.root);
    plan.moved = [(id_of(count), Moved::ToText(NewDefinition::Of(new_id(TEXT))))].into();
    assert_refused!(refusal(&made, &plan), record, CannotCarry::NoStringForText(property) if *property == count);
}
