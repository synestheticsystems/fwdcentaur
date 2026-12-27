use yrs::updates::decoder::Decode;
use yrs::{ReadTxn, Text, Transact, Update};

use super::Edit;
use crate::store::text::writing::{edits, KEY};
use crate::store::text::Texts;
use crate::store::Id;

fn read(bytes: &[u8]) -> Edit {
    Edit::read(bytes).unwrap()
}

#[test]
fn edits_put_together_without_being_made_are_the_one_they_amount_to() {
    // `yrs` keeps the pieces of such an edit apart, where a document joins them, and counts the ship as two.
    let one_by_one = edits(3, &[&|t, x| t.push(x, "a"), &|t, x| t.push(x, "\u{1F6A2}"), &|t, x| t.push(x, "c")]);
    let together = yrs::merge_updates_v2(&one_by_one).unwrap();
    let at_once = edits(3, &[&|t, x| t.push(x, "a\u{1F6A2}c")]);
    assert_ne!(together, at_once[0]);
    assert_eq!(read(&together), read(&at_once[0]));
}

#[test]
fn edits_that_differ_in_a_letter_a_writer_a_place_or_a_deletion_are_not_equal() {
    let first = |writer, text: &'static str| edits(writer, &[&move |t, x| t.push(x, text)]).remove(0);
    let base = read(&first(3, "board"));
    assert_eq!(base, read(&first(3, "board")));
    assert_ne!(base, read(&first(3, "Board")));
    assert_ne!(base, read(&first(4, "board")));
    let second = |at, gone| {
        edits(
            3,
            &[&|t, x| t.push(x, "board"), &move |t, x| t.insert(x, at, "s"), &move |t, x| t.remove_range(x, gone, 1)],
        )
    };
    assert_ne!(read(&second(0, 0)[1]), read(&second(5, 0)[1]));
    assert_ne!(read(&second(0, 1)[2]), read(&second(0, 2)[2]));
}

#[test]
fn an_edit_that_names_the_writers_of_its_deletions_in_another_order_is_the_same() {
    let board = edits(3, &[&|t, x| t.push(x, "board")]).remove(0);
    // Each of two writers adds a letter to the board and takes it away again.
    let [one, other] = [8, 16].map(|writer| {
        let document = yrs::Doc::with_client_id(writer);
        document.transact_mut().apply_update(Update::decode_v2(&board).unwrap()).unwrap();
        let before = document.transact().state_vector();
        let text = document.get_or_insert_text(KEY.to_string().as_str());
        text.push(&mut document.transact_mut(), "s");
        text.remove_range(&mut document.transact_mut(), 5, 1);
        let edit = document.transact().encode_diff_v2(&before);
        edit
    });
    // `yrs` writes these two in the order it was given them, which it does not with every two writers.
    let [first, second] = [[&one, &other], [&other, &one]].map(|pair| yrs::merge_updates_v2(pair).unwrap());
    assert_ne!(first, second);
    assert_eq!(read(&first), read(&second));
    assert_ne!(read(&first), read(&one));
}

#[test]
fn an_edit_is_the_same_under_another_key_but_for_the_key() {
    let edit = read(&edits(3, &[&|t, x| t.push(x, "board")])[0]);
    let other = Id([6; 32]);
    let moved = edit.with_keys(|key| (key == KEY).then_some(other)).unwrap();
    assert_eq!((edit.keys(), moved.keys()), ([KEY].into(), [other].into()));
    assert_ne!(edit, moved);
    assert_eq!(moved.with_keys(|_| Some(KEY)).unwrap(), edit);
    assert_eq!(edit.with_keys(|_| None), Err(KEY));
}

#[test]
fn a_log_is_split_by_its_writers() {
    let (ours, theirs) =
        (edits(3, &[&|t, x| t.push(x, "ours")]).remove(0), edits(4, &[&|t, x| t.push(x, "theirs")]).remove(0));
    let both = Texts::new();
    both.apply(&ours).unwrap();
    both.apply(&theirs).unwrap();
    assert_eq!(read(&both.state()).split_by_writers_of(&read(&ours)), (read(&ours), read(&theirs)));
}
