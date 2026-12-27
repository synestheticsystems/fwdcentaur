//! One row of the new store's file wrong or in other bytes, or what a record holds at present wrong, while every
//! event is right.

use yrs::updates::decoder::Decode;
use yrs::{ReadTxn, StateVector, Text, Transact, Update};

use super::counts_of_the_fixture;
use super::messages::{message, PLAIN};
use crate::findings::Check;
use crate::store::{Edit, Id, Property, State, Value};
use crate::test_stores::carried::{general, own_property, record, OLD};
use crate::test_stores::pair_of_folders::{became, faults_after_sql, PairOfFolders, NEW};

const TASK: &str = "Draw and hang the north pier's board";

#[test]
fn the_states_of_two_records_exchanged_in_their_rows_are_a_fault() {
    let [first, second] = [TASK, "Sweep the pier"].map(|title| became(record(title)));
    let state = |id| format!(r#"(SELECT "state_buffer" FROM "_ankurah_entity" WHERE "id" = '{id}')"#);
    let found = faults_after_sql(&format!(
        r#"CREATE TEMP TABLE "kept" AS SELECT {} AS "first", {} AS "second";
           UPDATE "_ankurah_entity" SET "state_buffer" = (SELECT "second" FROM "kept") WHERE "id" = '{first}';
           UPDATE "_ankurah_entity" SET "state_buffer" = (SELECT "first" FROM "kept") WHERE "id" = '{second}'"#,
        state(first),
        state(second),
    ));
    let expected = [
        Check::PresentValueNotOfEvents,
        Check::TextNotOfEvents,
        Check::ColumnNotThePresentValue,
        Check::ValueDiffers,
        Check::ReferenceDiffers,
        Check::JsonIdDiffers,
        Check::PresentValueByAnotherEvent,
        Check::PresentTextDiffers,
    ];
    assert_eq!(found, expected.into());
}

#[test]
fn a_row_that_says_something_else_is_a_fault() {
    let task = became(record(TASK));
    let last = NEW.events_of(&NEW.records[&task]).last().unwrap().id;
    for (sql, expected) in [
        (r#"CREATE TABLE "stray" ("id" TEXT)"#.to_owned(), &[Check::TableOfNoComponent][..]),
        (format!(r#"UPDATE "task" SET "status" = 'stuck' WHERE "id" = '{task}'"#), &[Check::ColumnNotThePresentValue]),
        (format!(r#"UPDATE "title" SET "title" = NULL WHERE "id" = '{task}'"#), &[Check::ColumnNotThePresentValue]),
        (format!(r#"UPDATE "task" SET "reason" = 'None' WHERE "id" = '{task}'"#), &[Check::ColumnNotThePresentValue]),
        (
            format!(r#"UPDATE "task" SET "labels" = jsonb('["x"]') WHERE "id" = '{task}'"#),
            &[Check::ColumnNotThePresentValue],
        ),
        (
            format!(r#"DELETE FROM "title" WHERE "id" = '{task}'"#),
            &[Check::TableRowsNotTheMembers, Check::NotInEveryComponentOfItsKind],
        ),
        (
            format!(
                r#"DELETE FROM "_ankurah_entity_model" WHERE "entity_id" = '{task}' AND "model_key" =
                   (SELECT "model_key" FROM "_ankurah_sqlite_model_map"
                    WHERE "materialization_table_name" = 'title')"#
            ),
            &[Check::MembershipRowsNotOfEvents, Check::NotInEveryComponentOfItsKind],
        ),
        (
            format!(
                r#"UPDATE "_ankurah_event" SET "attestations" = x'01000000000000000100000000000000AA'
                   WHERE "id" = '{last}'"#
            ),
            &[Check::Attested],
        ),
    ] {
        assert_eq!(faults_after_sql(&sql), expected.iter().copied().collect(), "{sql}");
    }
}

#[test]
fn a_column_named_after_an_id_is_a_fault() {
    let status = became(own_property(&OLD, "task", "status"));
    // The first forty bits of the id, five to a digit.
    let bits: String = status.0[..5].iter().map(|byte| format!("{byte:08b}")).collect();
    let digit = |at: usize| char::from_digit(u32::from_str_radix(&bits[at * 5..at * 5 + 5], 2).unwrap(), 32).unwrap();
    let column = format!("p_{}", (0..8).map(digit).collect::<String>());
    let found = faults_after_sql(&format!(
        r#"ALTER TABLE "task" RENAME COLUMN "status" TO "{column}"; UPDATE "_ankurah_sqlite_column_map"
           SET "column_name" = '{column}' WHERE "column_name" = 'status' AND "model_key" = (SELECT "model_key"
           FROM "_ankurah_sqlite_model_map" WHERE "materialization_table_name" = 'task')"#
    ));
    assert_eq!(found, [Check::NamedAfterAnId].into());
}

/// The checks that do not hold once what the record holds at present is changed, in its state and in every
/// row that is written from it.
fn assert_faults_in_state(id: Id, change: impl FnOnce(&mut State), expected: &[Check]) {
    let pair = PairOfFolders::copied();
    pair.change_new_states(|new| change(new.records.get_mut(&id).unwrap().state.as_mut().unwrap()));
    assert_eq!(pair.faults(), expected.iter().copied().collect());
}

#[test]
fn a_text_that_the_events_do_not_give_is_a_fault_though_every_row_says_it() {
    let reason = general("reason").1;
    assert_faults_in_state(
        became(record(TASK)),
        |state| {
            let document = yrs::Doc::with_client_id(1);
            for (key, text) in &state.texts {
                let place = document.get_or_insert_text(key.to_string().as_str());
                place.insert(&mut document.transact_mut(), 0, text);
            }
            let place = document.get_or_insert_text(reason.to_string().as_str());
            place.insert(&mut document.transact_mut(), 0, "Surely: ");
            state.text_bytes = document.transact().encode_state_as_update_v2(&StateVector::default());
            state.edit = Edit::read(&state.text_bytes).unwrap();
            state.texts.get_mut(&reason).unwrap().insert_str(0, "Surely: ");
        },
        &[Check::TextNotOfEvents, Check::PresentTextDiffers],
    );
}

/// The same log in bytes that the engine does not write: the first character in a piece of its own. The log
/// is of one text, which one writer wrote at once.
fn with_the_first_character_apart(state: &State) -> Vec<u8> {
    let writers = Update::decode_v2(&state.text_bytes).unwrap().state_vector();
    let writers: Vec<u64> = writers.iter().map(|(writer, _)| *writer).collect();
    let ([writer], [(key, text)]) = (&writers[..], &Vec::from_iter(&state.texts)[..]) else {
        panic!("the log has more than one writer or text")
    };
    let document = yrs::Doc::with_client_id(*writer);
    let place = document.get_or_insert_text(key.to_string().as_str());
    let (first, rest) = text.split_at(text.chars().next().unwrap().len_utf8());
    let pieces = [first, rest].map(|piece| {
        let before = document.transact().state_vector();
        place.push(&mut document.transact_mut(), piece);
        let written = document.transact().encode_diff_v2(&before);
        written
    });
    yrs::merge_updates_v2(&pieces).unwrap()
}

#[test]
fn a_log_that_stands_in_other_bytes_is_counted_and_is_no_fault() {
    let pair = PairOfFolders::copied();
    pair.change_new_states(|new| {
        let state = new.records.get_mut(&became(message(PLAIN))).unwrap().state.as_mut().unwrap();
        state.text_bytes = with_the_first_character_apart(state);
    });
    let judgement = pair.judged();
    assert!(judgement.passes(), "{judgement}");
    let mut expected = counts_of_the_fixture();
    expected.insert("logs of edits that are equal and stand in other bytes".to_owned(), 1);
    assert_eq!(judgement.counts, expected);
}

#[test]
fn a_present_value_that_the_events_do_not_give_is_a_fault_though_every_row_says_it() {
    let status = Property::Defined(became(own_property(&OLD, "task", "status")));
    let change = |state: &mut State| {
        state.values.get_mut(&status).unwrap().value = Some(Value::Text("on_hold".to_owned()));
    };
    let expected = [Check::PresentValueNotOfEvents, Check::ValueDiffers];
    assert_faults_in_state(became(record(TASK)), change, &expected);
}

#[test]
fn a_head_that_is_an_earlier_event_is_a_fault() {
    let task = became(record(TASK));
    let expected = [Check::HeadNotTheLastEvents, Check::HeadsDiffer];
    assert_faults_in_state(task, |state| state.head = vec![(1, task)], &expected);
}
