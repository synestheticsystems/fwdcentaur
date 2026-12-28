//! A table of the Commons' definitions that is not this crate's own, given to it from outside as a conversion of
//! another build's store gives it.

use ankurah::EntityId;
use fwd_store_convert_0_10::fwd::commons::table::{lines, Line, Sort, TABLE};
use fwd_store_convert_0_10::fwd::commons::{Minted, OfTwoCommits};

#[test]
fn a_table_whose_line_names_a_wrong_new_id_is_refused_with_that_line_and_no_other() {
    let is_the_line = |line: &&Line| (line.of, &*line.label, &*line.name) == (Sort::Property, "records.created", "by");
    let right = lines(TABLE).iter().find(is_the_line).and_then(|line| line.new).unwrap();
    let wrong = EntityId::from_bytes([1; 32]);
    let table = TABLE.replace(&right.to_base64(), &wrong.to_base64());

    assert!(Minted::of_lines(lines(TABLE)).is_ok());
    let OfTwoCommits(differing) = Minted::of_lines(lines(&table)).expect_err("a table with a wrong new id");
    let [line] = differing.as_slice() else { panic!("{differing:?}") };
    assert_eq!((&*line.label, &*line.name), ("records.created", "by"));
    assert_eq!((line.table, line.linked), (Some(wrong), Some(right)));
}

#[test]
fn a_table_that_is_right_and_not_this_crates_own_is_kept_as_it_was_given() {
    let without_a_note: Vec<Line> = lines(TABLE).into_iter().filter(|line| line.label != "records.note").collect();
    assert_ne!(without_a_note, lines(TABLE));
    assert_eq!(Minted::of_lines(without_a_note.clone()).unwrap().lines, without_a_note);
}
