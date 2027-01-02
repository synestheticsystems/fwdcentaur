//! What a sweep brings level, whatever made the two indexes differ.

use super::*;
use crate::keeping::search_index::handed_in::sweep::LEAST_DRIFT;
use crate::made_up_modules::Written;

#[test]
fn every_record_waits_again_when_the_vector_index_comes_back_empty() -> Tested {
    let mut indexes = Indexes::new()?;
    let mut embedder = CountsWords::new("counts");
    let tasks = [made_up::task("task-a", "Count the lanterns"), made_up::task("task-b", "Mend the sails")];
    let mut filling = indexes.filling()?;
    sweep(&mut filling, &tasks)?;
    embed(&mut filling, &mut embedder, &tasks)?;
    drop(filling);

    // As one does that was opened for a later model, and one that was deleted.
    indexes.vectors = ComparesAll::new("another");
    let mut filling = indexes.filling()?;
    let mut again = filling.sweep(DRIFT_ALLOWED)?;
    for task in &tasks {
        assert_eq!(again.hand_in(task)?, Handed::Unchanged, "no word is written again");
    }
    again.end()?;
    assert_eq!(waits(&mut filling), ["task-a", "task-b"]);
    embed(&mut filling, &mut CountsWords::new("another"), &tasks)?;
    assert_eq!(indexes.vectors.records(), [held("task-a"), held("task-b")]);
    Ok(())
}

#[test]
fn a_vector_whose_record_is_gone_is_taken_out_when_a_sweep_ends() -> Tested {
    let indexes = Indexes::new()?;
    let mut embedder = CountsWords::new("counts");
    let mut filling = indexes.filling()?;
    let kept = made_up::task("task-kept", "Count the lanterns");
    let deleted = made_up::comment("comment-a", "Seven lanterns were dark");
    embed(&mut filling, &mut embedder, &[kept, made_up::task("task-gone", "Sell the lanterns"), deleted])?;

    filling.sweep(DRIFT_ALLOWED)?.hand_in(&kept)?;
    assert_eq!(indexes.vectors.records().len(), 3, "a sweep that is not ended takes nothing out");
    assert_eq!(sweep(&mut filling, &[kept, made_up::deleted(deleted)])?, Swept { records: 1, relations: 0 });
    assert_eq!(indexes.vectors.records(), [held("task-kept")]);
    assert_eq!(indexes.near_lanterns(PROJECT)?, ["task-kept"]);
    Ok(())
}

#[test]
fn a_message_that_is_deleted_while_a_sweep_reads_keeps_no_vector_and_waits_for_none() -> Tested {
    let indexes = Indexes::new()?;
    let mut embedder = CountsWords::new("counts");
    let mut filling = indexes.filling()?;
    let with_a_vector = made_up::comment("comment-a", "Seven lanterns were dark");
    let without = made_up::comment("comment-b", "Eight lanterns were lit");
    embed(&mut filling, &mut embedder, &[with_a_vector])?;
    let mut sweep = filling.sweep(DRIFT_ALLOWED)?;
    for message in [with_a_vector, without] {
        sweep.hand_in(&message)?;
        assert_eq!(sweep.hand_in(&made_up::deleted(message))?, Handed::TakenOut);
    }
    sweep.end()?;
    assert_eq!(made_up::holding(&filling.search_index, "lanterns")?, NONE);
    assert_eq!(indexes.vectors.records(), []);
    assert_eq!(waits(&mut filling), NONE);
    Ok(())
}

/// The first process is cut off once the search index has a change and the vector index has not.
#[test]
fn a_filling_cut_off_between_the_two_indexes_is_mended_by_the_next_sweep() -> Tested {
    let indexes = Indexes::new()?;
    let mut embedder = CountsWords::new("counts");
    let edited = made_up::task("task-edited", "Count the lanterns");
    let moved = made_up::task("task-moved", "Trim the lanterns");
    let removed = made_up::comment("comment-removed", "Seven lanterns were dark");
    let mut filling = indexes.filling()?;
    embed(&mut filling, &mut embedder, &[edited, moved, removed])?;

    let edited = changed(made_up::task("task-edited", "Mend the sails"), b"2");
    let moved = VersionedRecord { project: "project-b", ..changed(moved, b"2") };
    indexes.vectors.is_broken.set(true);
    for change in [&edited, &moved, &made_up::deleted(removed)] {
        assert!(matches!(filling.hand_in(change), Err(FillingError::VectorIndex(_))));
    }
    indexes.vectors.is_broken.set(false);
    assert_eq!(indexes.near_lanterns(PROJECT)?.len(), 3, "the second index has none of the three");
    drop(filling);

    let mut filling = indexes.filling()?;
    let mut mending = filling.sweep(DRIFT_ALLOWED)?;
    for record in [&edited, &moved, &made_up::deleted(removed)] {
        assert_eq!(mending.hand_in(record)?, Handed::Unchanged, "the first index had them all");
    }
    mending.end()?;
    assert_eq!(indexes.vectors.records(), [held("task-edited"), held("task-moved")]);
    assert_eq!(waits(&mut filling), ["task-edited"]);
    assert_eq!(indexes.near_lanterns("project-b")?, ["task-moved"]);
    embed(&mut filling, &mut embedder, &[edited])?;
    assert_eq!(embedder.records_asked.last().map(String::as_str), Some("Mend the sails"));
    Ok(())
}

#[test]
fn a_sweep_has_a_record_that_moved_with_a_new_text_leave_its_project_and_wait() -> Tested {
    let indexes = Indexes::new()?;
    let mut embedder = CountsWords::new("counts");
    embed(&mut indexes.filling()?, &mut embedder, &[made_up::task("task-a", "Count the lanterns")])?;
    let moved = VersionedRecord { project: "project-b", ..made_up::task("task-a", "Trim the lanterns") };
    let moved = changed(moved, b"2");
    let mut filling = indexes.filling()?;
    for swept in ["once", "again"] {
        sweep(&mut filling, &[moved])?;
        assert_eq!(indexes.near_lanterns(PROJECT)?, NONE, "swept {swept}");
        assert_eq!(indexes.near_lanterns("project-b")?, ["task-a"], "by the text before, swept {swept}");
        assert_eq!(waits(&mut filling), ["task-a"], "swept {swept}");
    }
    let changes = indexes.vectors.written.borrow().iter().filter(|w| matches!(w, Written::ChangedFacts(_))).count();
    assert_eq!(changes, 1, "its facts are level after the first");
    Ok(())
}

#[test]
fn what_waits_goes_on_waiting_while_a_sweep_is_under_way_and_when_it_is_dropped() -> Tested {
    let indexes = Indexes::new()?;
    let mut filling = indexes.filling()?;
    filling.hand_in(&made_up::task("task-a", "Count the lanterns"))?;
    drop(filling.sweep(DRIFT_ALLOWED)?);
    assert_eq!(waits(&mut filling), ["task-a"]);
    Ok(())
}

#[test]
fn a_sweep_leaves_a_record_the_turns_it_has_had() -> Tested {
    let indexes = Indexes::new()?;
    let mut filling = indexes.filling()?;
    let tasks = [made_up::task("task-a", "Count the lanterns"), made_up::task("task-b", "Mend the sails")];
    sweep(&mut filling, &tasks)?;
    assert_eq!(filling.next_waiting(1), ["task-a"]);
    // One is written again and the other is not.
    sweep(&mut filling, &[changed(tasks[0], b"2"), tasks[1]])?;
    assert_eq!(filling.next_waiting(1), ["task-b"]);
    assert_eq!(filling.next_waiting(1), ["task-a"], "both have had one");
    Ok(())
}

#[test]
fn what_was_handed_in_through_a_dropped_sweep_is_not_undone_by_a_batch_on_its_way() -> Tested {
    let indexes = Indexes::new()?;
    let mut embedder = CountsWords::new("counts");
    let mut filling = indexes.filling()?;
    let comment = made_up::comment("comment-a", "Seven lanterns were dark");
    let batch = filling.batch(&[made_up::task("task-a", "Count the lanterns"), comment])?;
    let made = batch.embed(&mut embedder)?;
    let mut dropped = filling.sweep(DRIFT_ALLOWED)?;
    dropped.hand_in(&changed(made_up::task("task-a", "Count the sails"), b"2"))?;
    dropped.hand_in(&made_up::deleted(comment))?;
    drop(dropped);
    filling.put(made)?;
    assert_eq!(indexes.vectors.records(), []);
    assert_eq!(waits(&mut filling), ["task-a"], "for its new text, and the deleted message not at all");
    Ok(())
}

#[test]
fn a_record_that_a_dropped_sweep_wrote_waits_until_its_batch_is_made_and_its_text_is_seen_to_be_the_same() -> Tested {
    let indexes = Indexes::new()?;
    let mut embedder = CountsWords::new("counts");
    let mut filling = indexes.filling()?;
    let task = made_up::task("task-a", "Count the lanterns");
    embed(&mut filling, &mut embedder, &[task])?;
    // As after a change of status.
    let task = changed(task, b"2");
    filling.sweep(DRIFT_ALLOWED)?.hand_in(&task)?;
    assert_eq!(waits(&mut filling), ["task-a"], "the vector index was not asked");
    embed(&mut filling, &mut embedder, &[task])?;
    assert_eq!(waits(&mut filling), NONE);
    assert_eq!(embedder.records_asked.len(), 1, "and no vector was made anew");
    Ok(())
}

#[test]
fn a_record_that_is_refused_is_in_the_store_all_the_same_and_keeps_its_vector() -> Tested {
    let indexes = Indexes::new()?;
    let mut embedder = CountsWords::new("counts");
    let mut filling = indexes.filling()?;
    let task = made_up::task("task-a", "Count the lanterns");
    embed(&mut filling, &mut embedder, &[task])?;
    rusqlite::Connection::open(indexes.search_index())?.execute_batch(
        "CREATE TRIGGER no_record BEFORE UPDATE ON record BEGIN SELECT RAISE(ABORT, 'refused by a test'); END",
    )?;
    let mut sweep = filling.sweep(DRIFT_ALLOWED)?;
    assert!(matches!(sweep.hand_in(&changed(task, b"2")), Err(FillingError::SearchIndex(_))));
    sweep.end()?;
    assert_eq!(indexes.vectors.records(), [held("task-a")]);
    Ok(())
}

/// The file of words lacks a table at one hand-in, and has it again as the sweep is to end.
#[test]
fn a_sweep_that_the_file_of_words_failed_takes_no_vector_out() -> Tested {
    let indexes = Indexes::new()?;
    let mut embedder = CountsWords::new("counts");
    let mut filling = indexes.filling()?;
    let task = made_up::task("task-a", "Count the lanterns");
    embed(&mut filling, &mut embedder, &[task, made_up::task("task-not-met", "Trim the lanterns")])?;
    let another = rusqlite::Connection::open(indexes.search_index())?;
    let mut sweep = filling.sweep(DRIFT_ALLOWED)?;
    another.execute_batch("ALTER TABLE record RENAME TO put_aside")?;
    let failed_for = sweep.hand_in(&task).map_err(|failed| failed.failed_for());
    assert_eq!(failed_for, Err(Some(FailedFor::TheFile)));
    another.execute_batch("ALTER TABLE put_aside RENAME TO record")?;
    assert!(matches!(sweep.end(), Err(FillingError::SearchIndex(SearchIndexError::SweepFailed { .. }))));
    assert_eq!(indexes.vectors.records(), [held("task-a"), held("task-not-met")]);
    assert_eq!(filling.waiting(), None, "nothing was compared");
    Ok(())
}

/// One record has moved with a new text and its write is refused each time. Another has moved too.
#[test]
fn a_record_that_is_refused_keeps_its_words_and_its_vectors_facts_and_the_rest_of_a_first_sweep_ends() -> Tested {
    let indexes = Indexes::new()?;
    let mut embedder = CountsWords::new("counts");
    let mut filling = indexes.filling()?;
    let (refused, other) =
        (made_up::task("task-a", "Count the lanterns"), made_up::task("task-b", "Trim the lanterns"));
    embed(&mut filling, &mut embedder, &[refused, other])?;
    rusqlite::Connection::open(indexes.search_index())?.execute_batch(
        "CREATE TRIGGER no_record BEFORE INSERT ON record WHEN NEW.id = 'task-a'
         BEGIN SELECT RAISE(ABORT, 'refused by a test'); END",
    )?;
    let mut sweep = filling.sweep(DRIFT_ALLOWED)?;
    let moved = VersionedRecord { project: "project-b", ..changed(made_up::task("task-a", "Count the sails"), b"2") };
    let failed_for = sweep.hand_in(&moved).map_err(|failed| failed.failed_for());
    assert_eq!(failed_for, Err(Some(FailedFor::OneRecord)));
    sweep.hand_in(&VersionedRecord { project: "project-b", ..changed(other, b"2") })?;
    assert_eq!(sweep.end()?, Swept { records: 0, relations: 0 });

    assert!(filling.search_index.was_filled_whole()?);
    assert_eq!(made_up::holding(&filling.search_index, "lanterns")?, ["task-a", "task-b"]);
    assert_eq!(
        indexes.near_lanterns(PROJECT)?,
        ["task-a"],
        "its vector is of the text and the project it is held with"
    );
    assert_eq!(indexes.near_lanterns("project-b")?, ["task-b"]);
    assert_eq!(filling.waiting(), Some(0));
    Ok(())
}

/// The vector index fails at the first call of the sweep's end, in another filling at the second, and so
/// on until the end meets no failure.
#[test]
fn a_sweep_whose_end_the_vector_index_fails_at_leaves_right_what_waits() -> Tested {
    let of_each_call = [
        ("what is held is not known", vec!["task-new"]),
        ("what moved is not written", vec!["task-edited", "task-moved", "task-new"]),
        ("what is gone is not taken out", vec!["task-edited", "task-new"]),
        ("it is not made ready", vec!["task-edited", "task-new"]),
        ("it ends well", vec!["task-edited", "task-new"]),
    ];
    for (answered, (what, waiting)) in of_each_call.into_iter().enumerate() {
        let indexes = Indexes::new()?;
        let mut embedder = CountsWords::new("counts");
        let (edited, moved) = (made_up::task("task-edited", "Count lanterns"), made_up::task("task-moved", "Lanterns"));
        let gone = made_up::comment("comment-gone", "Seven lanterns were dark");
        embed(&mut indexes.filling()?, &mut embedder, &[edited, moved, gone])?;
        // The search index has two changes that the vector index has not, as after a crash.
        let edited = changed(made_up::task("task-edited", "Mend the sails"), b"2");
        let moved = VersionedRecord { project: "project-b", ..changed(moved, b"2") };
        for change in [edited, moved] {
            SearchIndex::open(&indexes.search_index())?.hand_in(&change)?;
        }

        let mut filling = indexes.filling()?;
        let gone_too = made_up::comment("comment-gone-too", "Eight lanterns were lit");
        let made = filling.batch(&[gone_too])?.embed(&mut embedder)?;
        let new = made_up::task("task-new", "Coil the ropes");
        let mut sweep = filling.sweep(DRIFT_ALLOWED)?;
        for record in [edited, moved, new] {
            sweep.hand_in(&record)?;
        }
        indexes.vectors.breaks_after.set(Some(answered));
        let ended = sweep.end();
        indexes.vectors.breaks_after.set(None);
        indexes.vectors.is_broken.set(false);
        assert_eq!(ended.is_ok(), what == "it ends well", "{what}: {ended:?}");
        assert_eq!(
            made_up::holding(&filling.search_index, "lanterns")?,
            ["task-moved"],
            "{what}: the words went first"
        );
        assert_eq!(waits(&mut filling), waiting, "{what}");

        // The batch that was on its way as the sweep ended, and then one of every record that is there.
        filling.put(made)?;
        embed(&mut filling, &mut embedder, &[edited, moved, new])?;
        assert_eq!(waits(&mut filling), NONE, "{what}");
        assert_eq!(indexes.near_lanterns("project-b")?, ["task-moved"], "{what}");
        assert_eq!(embedder.records_asked[4..], ["Mend the sails", "Coil the ropes"], "{what}");
        let gone_too = indexes.vectors.records().into_iter().find(|(record, _)| record == "comment-gone-too");
        assert_eq!(gone_too, None, "{what}");
    }
    Ok(())
}

#[test]
fn how_many_records_wait_is_not_known_until_a_sweep_has_compared_the_two_indexes() -> Tested {
    let indexes = Indexes::new()?;
    let mut filling = indexes.filling()?;
    let tasks = [made_up::task("task-a", "Count the lanterns"), made_up::task("task-b", "Mend the sails")];
    assert_eq!(filling.waiting(), None);
    filling.hand_in(&tasks[0])?;
    assert_eq!(filling.waiting(), None, "one waits, and no one knows what else is there");

    let compared = |filling: &mut Filling<&ComparesAll>, answered| {
        indexes.vectors.breaks_after.set(answered);
        let ended = sweep(filling, &tasks);
        indexes.vectors.breaks_after.set(None);
        indexes.vectors.is_broken.set(false);
        ended.is_ok()
    };
    assert!(!compared(&mut filling, Some(0)));
    assert!(filling.search_index.was_filled_whole()?, "the words are all there");
    assert_eq!(filling.waiting(), None);
    assert!(!compared(&mut filling, Some(1)), "it fails after it was compared");
    assert_eq!(filling.waiting(), Some(2));
    assert!(!compared(&mut filling, Some(0)));
    assert_eq!(filling.waiting(), Some(2), "what an earlier sweep found is known still");
    Ok(())
}

#[test]
fn a_vector_index_that_was_never_prepared_is_when_a_sweep_ends() -> Tested {
    let indexes = Indexes::new()?;
    let mut embedder = CountsWords::new("counts");
    let task = made_up::task("task-a", "Count the lanterns");
    let mut filling = indexes.filling()?;
    embed(&mut filling, &mut embedder, &[task])?;
    // As a crash leaves it that comes after the last batch was written.
    indexes.vectors.is_prepared.set(false);
    drop(filling);
    sweep(&mut indexes.filling()?, &[task, made_up::task("task-b", "Trim the lanterns")])?;
    assert_eq!(indexes.near_lanterns(PROJECT)?, ["task-a"], "while another waits");
    Ok(())
}

#[test]
fn a_search_index_that_was_emptied_fills_again_and_no_vector_is_made_anew() -> Tested {
    let indexes = Indexes::new()?;
    let mut embedder = CountsWords::new("counts");
    let tasks = [made_up::task("task-a", "Count the lanterns"), made_up::task("task-b", "Mend the sails")];
    let mut filling = indexes.filling()?;
    embed(&mut filling, &mut embedder, &tasks)?;
    drop(filling);

    std::fs::remove_file(indexes.search_index())?;
    let mut filling = indexes.filling()?;
    assert_eq!(made_up::holding(&filling.search_index, "lanterns")?, NONE);
    sweep(&mut filling, &tasks)?;
    assert_eq!(made_up::holding(&filling.search_index, "lanterns")?, ["task-a"]);
    assert_eq!(filling.waiting(), Some(0));
    assert_eq!(embedder.records_asked.len(), 2);
    Ok(())
}

#[test]
fn the_filling_says_when_the_words_have_drifted_and_a_sweep_brings_them_right() -> Tested {
    let indexes = Indexes::new()?;
    let mut filling = indexes.filling()?;
    let task = made_up::task("task-a", "Count the lanterns");
    filling.hand_in(&task)?;
    assert!(!filling.words_have_drifted(DRIFT_ALLOWED)?);
    made_up::rewrite(&mut filling.search_index, "task-a", LEAST_DRIFT)?;
    assert!(filling.words_have_drifted(DRIFT_ALLOWED)?);
    sweep(&mut filling, &[task])?;
    assert!(!filling.words_have_drifted(DRIFT_ALLOWED)?);
    Ok(())
}
