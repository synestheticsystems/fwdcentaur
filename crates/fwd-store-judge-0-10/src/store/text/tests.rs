use yrs::{ReadTxn, Text, Transact};

use super::{Edit, TextError, Texts};
use crate::store::Id;

const KEY: Id = Id([5; 32]);

type Make<'a> = &'a dyn Fn(&yrs::TextRef, &mut yrs::TransactionMut<'_>);

/// The edits that `makes` makes in a document of the writer, one after another.
fn edits(writer: u64, makes: &[Make<'_>]) -> Vec<Vec<u8>> {
    let document = yrs::Doc::with_client_id(writer);
    let text = document.get_or_insert_text(KEY.to_string().as_str());
    let mut edits = Vec::new();
    for make in makes {
        let before = document.transact().state_vector();
        make(&text, &mut document.transact_mut());
        edits.push(document.transact().encode_diff_v2(&before));
    }
    edits
}

fn read(bytes: &[u8]) -> Edit {
    Edit::read(bytes).unwrap()
}

#[test]
fn edits_made_again_in_their_order_give_the_text_and_its_log() {
    let edits =
        edits(3, &[&|t, x| t.push(x, "The board"), &|t, x| t.insert(x, 4, "wet "), &|t, x| t.remove_range(x, 0, 4)]);
    let texts = Texts::new();
    for edit in &edits {
        texts.apply(edit).unwrap();
    }
    assert_eq!(texts.read().unwrap(), [(KEY, "wet board".to_owned())].into());
    let again = Texts::of_state(&texts.state()).unwrap();
    assert_eq!(read(&again.state()), read(&texts.state()));
}

#[test]
fn an_edit_that_builds_on_one_that_is_not_there_is_refused() {
    let edits = edits(3, &[&|t, x| t.push(x, "The board"), &|t, x| t.push(x, " is wet")]);
    assert!(matches!(Texts::new().apply(&edits[1]), Err(TextError::Pending)));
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

#[test]
fn what_is_no_text_under_an_id_is_refused() {
    let document = yrs::Doc::with_client_id(3);
    document.get_or_insert_text("title").push(&mut document.transact_mut(), "a");
    let named = document.transact().encode_diff_v2(&Default::default());
    assert!(matches!(Edit::read(&named), Err(TextError::Key)));
    let document = yrs::Doc::with_client_id(3);
    let text = document.get_or_insert_text(KEY.to_string().as_str());
    text.insert_embed(&mut document.transact_mut(), 0, yrs::Any::from(1));
    let embedded = document.transact().encode_diff_v2(&Default::default());
    assert!(matches!(Edit::read(&embedded), Err(TextError::Content)));
    assert!(matches!(Edit::read(b"no edit"), Err(TextError::Unreadable(_))));
}
