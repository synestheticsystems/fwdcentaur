//! When the vector index is prepared to be asked: once at the end of a batch that wrote into it, after each part of
//! what a sweep finds has moved, and not for a change that is handed in by itself: whoever hands in a round of them
//! prepares it at the end of the round.

use super::*;
use crate::made_up_modules::Written;

/// How often the vector index was prepared while a batch of `records` was begun.
fn prepared_for_a_batch_of(
    indexes: &Indexes,
    filling: &mut Filling<&ComparesAll>,
    records: &[VersionedRecord<'_>],
) -> Result<usize, FillingError> {
    let before = indexes.vectors.times_prepared();
    filling.batch(records)?;
    Ok(indexes.vectors.times_prepared() - before)
}

#[test]
fn a_batch_that_only_changes_facts_or_only_takes_a_deleted_message_out_ends_with_one_preparing() -> Tested {
    let indexes = Indexes::new()?;
    let mut embedder = CountsWords::new("counts");
    let mut filling = indexes.filling()?;
    let tasks = [made_up::task("task-a", "Count the lanterns"), made_up::task("task-b", "Mend the sails")];
    let comment = made_up::comment("comment-a", "Seven lanterns were dark");
    embed(&mut filling, &mut embedder, &tasks)?;
    embed(&mut filling, &mut embedder, &[comment])?;

    let moved = tasks.map(|task| VersionedRecord { project: "project-b", ..changed(task, b"2") });
    assert_eq!(prepared_for_a_batch_of(&indexes, &mut filling, &moved)?, 1, "once for both");
    assert_eq!(indexes.near_lanterns("project-b")?, ["task-a", "task-b"]);
    assert_eq!(prepared_for_a_batch_of(&indexes, &mut filling, &[made_up::deleted(comment)])?, 1);
    assert_eq!(indexes.vectors.records(), [held("task-a"), held("task-b")]);
    assert_eq!(embedder.records_asked.len(), 3, "and no vector is made anew");
    Ok(())
}

#[test]
fn a_batch_that_writes_a_blank_text_and_changes_facts_ends_with_one_preparing() -> Tested {
    let indexes = Indexes::new()?;
    let mut filling = indexes.filling()?;
    let task = made_up::task("task-a", "Count the lanterns");
    embed(&mut filling, &mut CountsWords::new("counts"), &[task])?;
    let moved = VersionedRecord { project: "project-b", ..changed(task, b"2") };
    let blank = made_up::comment("comment-blank", " ");
    assert_eq!(prepared_for_a_batch_of(&indexes, &mut filling, &[blank, moved])?, 1);
    Ok(())
}

#[test]
fn a_batch_of_records_that_wait_or_that_are_held_as_they_are_prepares_nothing() -> Tested {
    let indexes = Indexes::new()?;
    let mut filling = indexes.filling()?;
    let task = made_up::task("task-a", "Count the lanterns");
    embed(&mut filling, &mut CountsWords::new("counts"), &[task])?;
    let never_held = made_up::deleted(made_up::comment("comment-a", "Seven lanterns were dark"));
    let batch = [made_up::task("task-b", "Mend the sails"), changed(task, b"2"), never_held];
    assert_eq!(prepared_for_a_batch_of(&indexes, &mut filling, &batch)?, 0);
    assert_eq!(waits(&mut filling), ["task-b"]);
    assert_eq!(prepared_for_a_batch_of(&indexes, &mut filling, &[])?, 0);
    Ok(())
}

#[test]
fn a_change_that_is_handed_in_by_itself_prepares_nothing_and_the_vector_index_can_be_asked() -> Tested {
    let indexes = Indexes::new()?;
    let mut filling = indexes.filling()?;
    let task = made_up::task("task-a", "Count the lanterns");
    let comment = made_up::comment("comment-a", "Seven lanterns were dark");
    embed(&mut filling, &mut CountsWords::new("counts"), &[task, comment])?;
    let before = indexes.vectors.times_prepared();
    filling.hand_in(&VersionedRecord { project: "project-b", ..changed(task, b"2") })?;
    filling.hand_in(&made_up::deleted(comment))?;
    assert_eq!(indexes.vectors.times_prepared(), before);
    assert_eq!(indexes.near_lanterns("project-b")?, ["task-a"]);
    filling.vector_index_mut().prepare()?;
    assert_eq!(indexes.vectors.times_prepared(), before + 1, "and then once for the round of both");
    Ok(())
}

/// 130 is twice as many as may wait and two more, and 64 as many as may.
#[test]
fn a_sweep_that_finds_many_moved_never_has_more_changes_wait_than_may() -> Tested {
    for (how_many, between_two_preparings) in [(130, vec![64, 64, 2]), (64, vec![64])] {
        let indexes = Indexes::new()?;
        let mut filling = indexes.filling()?;
        let ids: Vec<String> = (0..how_many).map(|n| format!("task-{n:03}")).collect();
        let tasks: Vec<_> = ids.iter().map(|id| made_up::task(id, "Count the lanterns")).collect();
        embed(&mut filling, &mut CountsWords::new("counts"), &tasks)?;
        embed(&mut filling, &mut CountsWords::new("counts"), &[made_up::task("task-gone", "Sell the lanterns")])?;
        indexes.vectors.written.take();

        let moved: Vec<_> =
            tasks.iter().map(|task| VersionedRecord { project: "project-b", ..changed(*task, b"2") }).collect();
        sweep(&mut filling, &moved)?;
        let written = indexes.vectors.written.take();
        assert_eq!(written.last(), Some(&Written::Prepared), "nothing is left to wait");
        let changes = |part: &[Written]| part.iter().filter(|call| matches!(call, Written::ChangedFacts(_))).count();
        let mut parts: Vec<usize> = written.split(|call| *call == Written::Prepared).map(changes).collect();
        assert_eq!(parts.pop(), Some(0), "after the last preparing");
        assert_eq!(parts, between_two_preparings);
        let taken_out = Written::TookOut(vec!["task-gone".to_owned()]);
        assert_eq!(written.iter().filter(|call| **call == taken_out).count(), 1);

        let rows = indexes.vectors.rows.borrow();
        let is_level = |row: &RecordVector| row.facts.project == "project-b" && row.vector.is_some();
        assert_eq!((rows.len(), rows.values().filter(|row| is_level(row)).count()), (how_many, how_many));
        assert_eq!(filling.waiting(), Some(0));
    }
    Ok(())
}
