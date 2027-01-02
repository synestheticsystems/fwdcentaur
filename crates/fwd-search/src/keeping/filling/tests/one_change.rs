//! One change handed in: what of the two indexes it changes.

use super::*;

#[test]
fn an_edit_past_the_opening_of_a_body_leaves_its_vector_standing() -> Tested {
    let indexes = Indexes::new()?;
    let mut embedder = CountsWords::new("counts");
    let mut filling = indexes.filling()?;
    let long = "at dusk ".repeat(500);
    let (before, after) = (format!("{long}by one"), format!("{long}by two"));
    embed(&mut filling, &mut embedder, &[with_a_body("task-a", "Count the lanterns", &before)])?;

    filling.hand_in(&changed(with_a_body("task-a", "Count the lanterns", &after), b"2"))?;
    assert_eq!(waits(&mut filling), NONE);
    assert_eq!(made_up::holding(&filling.search_index, "two")?, ["task-a"], "and it is found by the new word");
    Ok(())
}

#[test]
fn an_edit_of_a_title_makes_its_vector_wait_again() -> Tested {
    let indexes = Indexes::new()?;
    let mut embedder = CountsWords::new("counts");
    let mut filling = indexes.filling()?;
    embed(&mut filling, &mut embedder, &[made_up::task("task-a", "Count the lanterns")])?;
    filling.hand_in(&changed(made_up::task("task-a", "Count the sails"), b"2"))?;
    assert_eq!(waits(&mut filling), ["task-a"]);
    Ok(())
}

#[test]
fn an_edit_that_is_taken_back_before_its_batch_waits_no_more() -> Tested {
    let indexes = Indexes::new()?;
    let mut embedder = CountsWords::new("counts");
    let mut filling = indexes.filling()?;
    let task = made_up::task("task-a", "Count the lanterns");
    embed(&mut filling, &mut embedder, &[task])?;
    filling.hand_in(&changed(made_up::task("task-a", "Count the sails"), b"2"))?;
    filling.hand_in(&changed(task, b"3"))?;
    assert_eq!(waits(&mut filling), NONE);
    Ok(())
}

/// The vector index fails at its first call for the change, and in another filling at its second.
#[test]
fn a_change_that_the_vector_index_failed_at_waits_until_it_is_handed_in_again() -> Tested {
    for answered in [0, 1] {
        let indexes = Indexes::new()?;
        let mut embedder = CountsWords::new("counts");
        let mut filling = indexes.filling()?;
        let task = made_up::task("task-a", "Count the lanterns");
        embed(&mut filling, &mut embedder, &[task])?;

        let moved = VersionedRecord { project: "project-b", ..changed(task, b"2") };
        indexes.vectors.breaks_after.set(Some(answered));
        assert!(matches!(filling.hand_in(&moved), Err(FillingError::VectorIndex(_))));
        indexes.vectors.is_broken.set(false);
        assert_eq!(waits(&mut filling), ["task-a"], "after {answered} calls");

        assert_eq!(filling.hand_in(&moved)?, Handed::Unchanged, "the search index had it");
        assert_eq!(waits(&mut filling), NONE, "after {answered} calls");
        assert_eq!(indexes.near_lanterns("project-b")?, ["task-a"]);
        assert_eq!(embedder.records_asked.len(), 1, "and no vector was made anew");
    }
    Ok(())
}

#[test]
fn a_record_taken_out_of_the_search_index_is_taken_out_of_the_vector_index() -> Tested {
    let indexes = Indexes::new()?;
    let mut embedder = CountsWords::new("counts");
    let mut filling = indexes.filling()?;
    let comment = made_up::comment("comment-a", "Seven lanterns were dark");
    embed(&mut filling, &mut embedder, &[comment])?;
    assert_eq!(filling.hand_in(&made_up::deleted(comment))?, Handed::TakenOut);
    assert_eq!(indexes.vectors.records(), []);
    Ok(())
}

#[test]
fn a_record_that_moves_project_keeps_its_vector_and_is_found_in_its_new_project() -> Tested {
    let indexes = Indexes::new()?;
    let mut embedder = CountsWords::new("counts");
    let mut filling = indexes.filling()?;
    let task = made_up::task("task-a", "Count the lanterns");
    embed(&mut filling, &mut embedder, &[task])?;
    filling.hand_in(&VersionedRecord { project: "project-b", ..changed(task, b"2") })?;
    assert_eq!(indexes.near_lanterns("project-b")?, ["task-a"]);
    assert_eq!(indexes.near_lanterns(PROJECT)?, NONE);
    assert_eq!(waits(&mut filling), NONE);
    assert_eq!(embedder.records_asked.len(), 1, "no vector is made anew");
    Ok(())
}

#[test]
fn a_record_that_moves_with_a_new_text_has_left_its_project_at_once_and_waits() -> Tested {
    for in_a_batch in [false, true] {
        let indexes = Indexes::new()?;
        let mut embedder = CountsWords::new("counts");
        let mut filling = indexes.filling()?;
        embed(&mut filling, &mut embedder, &[made_up::task("task-a", "Count the lanterns")])?;
        let edited = changed(made_up::task("task-a", "Trim the lanterns"), b"2");
        let moved = VersionedRecord { project: "project-b", ..edited };
        if in_a_batch {
            filling.batch(&[moved])?;
        } else {
            filling.hand_in(&moved)?;
        }
        assert_eq!(indexes.near_lanterns(PROJECT)?, NONE, "in a batch: {in_a_batch}");
        assert_eq!(indexes.near_lanterns("project-b")?, ["task-a"], "by the text before, in a batch: {in_a_batch}");
        assert_eq!(waits(&mut filling), ["task-a"], "in a batch: {in_a_batch}");

        embed(&mut filling, &mut embedder, &[moved])?;
        assert_eq!(embedder.records_asked, ["Count the lanterns", "Trim the lanterns"]);
        assert_eq!(waits(&mut filling), NONE);
    }
    Ok(())
}

#[test]
fn a_comment_that_begins_to_ask_with_a_new_text_is_a_question_at_once_and_waits() -> Tested {
    let indexes = Indexes::new()?;
    let mut embedder = CountsWords::new("counts");
    let mut filling = indexes.filling()?;
    let comment = made_up::comment("message-a", "Seven lanterns were dark");
    embed(&mut filling, &mut embedder, &[comment])?;
    let fields = made_up::message(true, "Which lanterns were dark");
    filling.hand_in(&VersionedRecord { fields, ..changed(comment, b"2") })?;
    let kind = indexes.vectors.rows.borrow()["message-a"].facts.kind;
    assert_eq!((kind, waits(&mut filling)), (SearchedKind::Question, vec!["message-a".to_owned()]));
    Ok(())
}

#[test]
fn a_message_that_begins_to_ask_keeps_its_vector_and_is_found_as_a_question() -> Tested {
    let indexes = Indexes::new()?;
    let mut embedder = CountsWords::new("counts");
    let mut filling = indexes.filling()?;
    let comment = made_up::comment("message-a", "Which lanterns were dark");
    embed(&mut filling, &mut embedder, &[comment])?;
    let fields = made_up::message(true, "Which lanterns were dark");
    filling.hand_in(&VersionedRecord { fields, ..changed(comment, b"2") })?;
    let kind = indexes.vectors.rows.borrow()["message-a"].facts.kind;
    assert_eq!((kind, waits(&mut filling)), (SearchedKind::Question, vec![]));
    Ok(())
}

#[test]
fn one_changed_record_is_compared_without_reading_every_vector_that_is_held() -> Tested {
    let indexes = Indexes::new()?;
    let mut embedder = CountsWords::new("counts");
    let mut filling = indexes.filling()?;
    let task = made_up::task("task-a", "Count the lanterns");
    let comment = made_up::comment("comment-a", "Seven lanterns were dark");
    embed(&mut filling, &mut embedder, &[task, comment])?;
    // After a change of status alone it is asked once, for what it holds, and nothing is written.
    indexes.vectors.breaks_after.set(Some(1));
    filling.hand_in(&changed(task, b"2"))?;
    indexes.vectors.breaks_after.set(None);
    filling.hand_in(&changed(made_up::task("task-a", "Mend the sails"), b"3"))?;
    filling.hand_in(&made_up::deleted(comment))?;
    assert_eq!(indexes.vectors.read_whole.get(), 0);
    sweep(&mut filling, &[task])?;
    assert_eq!(indexes.vectors.read_whole.get(), 1, "and a sweep reads them once");
    Ok(())
}

#[test]
fn one_changed_relation_changes_the_ties_and_makes_no_vector() -> Tested {
    let indexes = Indexes::new()?;
    let mut embedder = CountsWords::new("counts");
    let mut filling = indexes.filling()?;
    embed(&mut filling, &mut embedder, &[made_up::task("task-a", "Count the lanterns")])?;
    let relation = made_up::relation("relation-a", "worked_in", "task-a", "scope-quay");
    assert_eq!(filling.hand_in_relation(&relation)?, Handed::Written);
    assert_eq!(made_up::ties_of(&filling.search_index, "task-a")?.len(), 1);
    let retracted = VersionedRelation { status: "retracted", version: b"2", ..relation };
    assert_eq!(filling.hand_in_relation(&retracted)?, Handed::Written);
    assert_eq!(made_up::ties_of(&filling.search_index, "task-a")?, []);
    assert_eq!((waits(&mut filling).len(), embedder.records_asked.len()), (0, 1));

    let mut all = filling.sweep(DRIFT_ALLOWED)?;
    all.hand_in_relation(&retracted)?;
    assert_eq!(all.end()?, Swept { records: 1, relations: 0 }, "and a sweep counts a relation as met");
    Ok(())
}
