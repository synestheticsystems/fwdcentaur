//! What is in the store and could not be read while a sweep ran: it is not taken for what is gone.

use super::*;
use crate::keeping::search_index::ties::{Tie, TieKind};

/// The tie of a task that is worked in the scope on the quay.
fn on_the_quay() -> Tie {
    Tie { thing: "scope-quay".into(), kind: TieKind::WorkedIn }
}

#[test]
fn a_record_that_could_not_be_read_keeps_all_that_is_held_of_it_and_the_rest_of_the_sweep_ends() -> Tested {
    let indexes = Indexes::new()?;
    let mut embedder = CountsWords::new("counts");
    let mut filling = indexes.filling()?;
    let unread = made_up::task("task-unread", "Count the lanterns");
    let moved = made_up::task("task-moved", "Trim the lanterns");
    let gone = made_up::task("task-gone", "Sell the lanterns");
    embed(&mut filling, &mut embedder, &[unread, moved, gone])?;
    let tie = made_up::relation("relation-a", "worked_in", "task-unread", "scope-quay");
    filling.hand_in_relation(&tie)?;

    let mut sweep = filling.sweep(DRIFT_ALLOWED)?;
    sweep.hand_in(&VersionedRecord { project: "project-b", ..changed(moved, b"2") })?;
    sweep.hand_in_relation(&tie)?;
    sweep.could_not_be_read("task-unread");
    assert_eq!(sweep.end()?, Swept { records: 1, relations: 0 });

    assert_eq!(made_up::holding(&filling.search_index, "lanterns")?, ["task-moved", "task-unread"]);
    assert_eq!(made_up::ties_of(&filling.search_index, "task-unread")?, [on_the_quay()]);
    assert_eq!(indexes.vectors.records(), [held("task-moved"), held("task-unread")]);
    assert_eq!(indexes.near_lanterns(PROJECT)?, ["task-unread"]);
    assert_eq!(indexes.near_lanterns("project-b")?, ["task-moved"]);
    assert_eq!(filling.waiting(), Some(0));
    Ok(())
}

#[test]
fn a_record_that_waits_and_could_not_be_read_waits_on_with_the_turns_it_has_had() -> Tested {
    let indexes = Indexes::new()?;
    let mut filling = indexes.filling()?;
    let edited = made_up::task("task-a", "Count the lanterns");
    embed(&mut filling, &mut CountsWords::new("counts"), &[edited])?;
    filling.hand_in(&changed(made_up::task("task-a", "Count the sails"), b"2"))?;
    let new = made_up::task("task-b", "Mend the nets");
    filling.hand_in(&new)?;
    assert_eq!(filling.next_waiting(1), ["task-a"]);

    let mut sweep = filling.sweep(DRIFT_ALLOWED)?;
    sweep.could_not_be_read("task-a");
    sweep.hand_in(&new)?;
    sweep.end()?;
    assert_eq!(filling.waiting(), Some(2));
    assert_eq!(filling.next_waiting(1), ["task-b"], "the other had its turn");
    assert_eq!(indexes.vectors.records(), [held("task-a")], "the vector of its old text stands meanwhile");
    Ok(())
}

#[test]
fn a_relation_that_could_not_be_read_keeps_its_tie_and_one_that_is_gone_does_not() -> Tested {
    let indexes = Indexes::new()?;
    let mut filling = indexes.filling()?;
    let task = made_up::task("task-a", "Count the lanterns");
    filling.hand_in_relation(&made_up::relation("relation-unread", "worked_in", "task-a", "scope-quay"))?;
    filling.hand_in_relation(&made_up::relation("relation-gone", "worked_in", "task-a", "scope-mole"))?;
    let mut sweep = filling.sweep(DRIFT_ALLOWED)?;
    sweep.hand_in(&task)?;
    sweep.relation_could_not_be_read("relation-unread");
    assert_eq!(sweep.end()?, Swept { records: 0, relations: 1 });
    assert_eq!(made_up::ties_of(&filling.search_index, "task-a")?, [on_the_quay()]);
    Ok(())
}

#[test]
fn a_first_filling_ends_though_a_record_could_not_be_read_and_the_others_wait_for_their_vectors() -> Tested {
    let indexes = Indexes::new()?;
    let mut filling = indexes.filling()?;
    let mut sweep = filling.sweep(DRIFT_ALLOWED)?;
    sweep.hand_in(&made_up::task("task-a", "Count the lanterns"))?;
    sweep.could_not_be_read("task-unread");
    sweep.end()?;
    assert!(filling.search_index.was_filled_whole()?);
    assert_eq!(filling.waiting(), Some(1));
    assert_eq!(waits(&mut filling), ["task-a"], "of the other nothing is known, so it does not wait");
    Ok(())
}

#[test]
fn what_was_handed_in_of_a_record_stands_whether_it_could_not_be_read_before_or_after() -> Tested {
    for is_read_first in [false, true] {
        let indexes = Indexes::new()?;
        let mut embedder = CountsWords::new("counts");
        let mut filling = indexes.filling()?;
        let moved = made_up::task("task-moved", "Count the lanterns");
        let message = made_up::comment("comment-a", "Seven lanterns were dark");
        embed(&mut filling, &mut embedder, &[moved, message])?;

        let mut sweep = filling.sweep(DRIFT_ALLOWED)?;
        for record in [VersionedRecord { project: "project-b", ..changed(moved, b"2") }, made_up::deleted(message)] {
            if is_read_first {
                sweep.hand_in(&record)?;
            }
            sweep.could_not_be_read(record.id);
            if !is_read_first {
                sweep.hand_in(&record)?;
            }
        }
        sweep.end()?;
        assert_eq!(indexes.vectors.records(), [held("task-moved")], "read first: {is_read_first}");
        assert_eq!(indexes.near_lanterns("project-b")?, ["task-moved"], "read first: {is_read_first}");
        assert_eq!(filling.waiting(), Some(0), "read first: {is_read_first}");
    }
    Ok(())
}
