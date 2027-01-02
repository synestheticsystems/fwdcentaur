//! What waits for a vector, and the three steps of a batch that makes them.

use super::*;

#[test]
fn a_record_waits_until_a_vector_is_made_from_its_text() -> Tested {
    let indexes = Indexes::new()?;
    let mut embedder = CountsWords::new("counts");
    let mut filling = indexes.filling()?;
    let task = made_up::task("task-a", "Count the lanterns");
    filling.hand_in(&task)?;
    assert_eq!(waits(&mut filling), ["task-a"]);

    embed(&mut filling, &mut embedder, &[task])?;
    assert_eq!(waits(&mut filling), NONE);
    assert_eq!(indexes.near_lanterns(PROJECT)?, ["task-a"], "and it is prepared to be asked");
    // The same text at another version, as after a change of status.
    filling.hand_in(&changed(task, b"2"))?;
    assert_eq!(waits(&mut filling), NONE);
    Ok(())
}

#[test]
fn the_filling_says_how_many_records_still_wait_for_a_vector() -> Tested {
    let indexes = Indexes::new()?;
    let mut embedder = CountsWords::new("counts");
    let mut filling = indexes.filling()?;
    let elsewhere = VersionedRecord { project: "project-b", ..made_up::task("task-c", "Coil ropes") };
    let all = [made_up::task("task-a", "Count the lanterns"), made_up::task("task-b", "Mend the sails"), elsewhere];
    sweep(&mut filling, &all)?;
    assert_eq!(filling.waiting(), Some(3), "of every project");
    embed(&mut filling, &mut embedder, &all[..1])?;
    assert_eq!(filling.waiting(), Some(2));
    Ok(())
}

#[test]
fn records_have_their_turns_in_rounds_and_a_new_text_comes_before_what_was_tried() -> Tested {
    let indexes = Indexes::new()?;
    let mut filling = indexes.filling()?;
    let tasks =
        [("task-a", "Lanterns"), ("task-b", "Sails"), ("task-c", "Ropes")].map(|(id, title)| made_up::task(id, title));
    for task in &tasks {
        filling.hand_in(task)?;
    }
    assert_eq!(filling.next_waiting(2), ["task-a", "task-b"]);
    assert_eq!(filling.next_waiting(2), ["task-c", "task-a"], "the one that had none comes first");
    // Two turns, one and one. A status that changes gives no other text to try, and a title does.
    filling.hand_in(&changed(tasks[0], b"2"))?;
    filling.hand_in(&changed(made_up::task("task-c", "Oil"), b"2"))?;
    assert_eq!(filling.next_waiting(10), ["task-c", "task-b", "task-a"]);
    Ok(())
}

/// Three tasks and a comment that is dark, which is the first by its id.
fn one_of_four_is_dark() -> [VersionedRecord<'static>; 4] {
    [
        made_up::comment("a-comment", "Seven lanterns were dark"),
        made_up::task("task-b", "Count the lanterns"),
        made_up::task("task-c", "Mend the sails"),
        made_up::task("task-d", "Coil the ropes"),
    ]
}

/// Takes the next two of `records` through the three steps of a batch, and gives what was refused.
fn embed_the_next_two(
    filling: &mut Filling<&ComparesAll>,
    embedder: &mut CountsWords,
    records: &[VersionedRecord<'_>],
) -> Result<Vec<RefusedRecord>, FillingError> {
    let next = filling.next_waiting(2);
    let is_next = |record: &&VersionedRecord<'_>| next.iter().any(|id| id == record.id);
    let records: Vec<VersionedRecord<'_>> = records.iter().filter(is_next).copied().collect();
    let mut made = filling.batch(&records)?.embed(embedder)?;
    let refused = std::mem::take(&mut made.refused);
    filling.put(made)?;
    Ok(refused)
}

#[test]
fn a_text_without_numbers_is_refused_alone_and_waits_on_behind_the_others() -> Tested {
    let indexes = Indexes::new()?;
    let mut embedder = CountsWords::new("counts");
    embedder.no_numbers_for = Some("dark");
    let mut filling = indexes.filling()?;
    let mut records = one_of_four_is_dark();
    sweep(&mut filling, &records)?;

    let refused = embed_the_next_two(&mut filling, &mut embedder, &records)?;
    assert_eq!(refused.iter().map(|refused| refused.record.as_str()).collect::<Vec<_>>(), ["a-comment"]);
    assert!(matches!(refused[0].why, NoVectors::NotFinite { .. }), "{refused:?}");
    assert_eq!(indexes.vectors.records(), [held("task-b")], "the other of its batch has its vector");
    assert!(embed_the_next_two(&mut filling, &mut embedder, &records)?.is_empty(), "it is not asked for again yet");
    assert_eq!(indexes.vectors.records(), ["task-b", "task-c", "task-d"].map(held));
    assert_eq!((waits(&mut filling), filling.waiting()), (vec!["a-comment".to_owned()], Some(1)), "and is counted");

    assert_eq!(embed_the_next_two(&mut filling, &mut embedder, &records)?.len(), 1, "it is never given up");
    records[0] = changed(made_up::comment("a-comment", "Seven lanterns were lit"), b"2");
    assert!(embed_the_next_two(&mut filling, &mut embedder, &records)?.is_empty());
    assert_eq!(filling.waiting(), Some(0));
    Ok(())
}

#[test]
fn a_refused_record_comes_with_the_hash_of_the_text_that_was_refused_though_it_was_edited_meanwhile() -> Tested {
    let indexes = Indexes::new()?;
    let mut embedder = CountsWords::new("counts");
    embedder.no_numbers_for = Some("dark");
    let mut filling = indexes.filling()?;
    let dark = made_up::comment("comment-a", "Seven lanterns were dark");
    let lit = changed(made_up::comment("comment-a", "Seven lanterns were lit"), b"2");
    for edited_meanwhile in [false, true] {
        let batch = filling.batch(&[dark])?;
        if edited_meanwhile {
            filling.hand_in(&lit)?;
        }
        let refused = batch.embed(&mut embedder)?.refused;
        let refused: Vec<_> = refused.iter().map(|refused| (refused.record.as_str(), refused.text_hash)).collect();
        assert_eq!(refused, [("comment-a", dark.embedded_text().hash())], "edited: {edited_meanwhile}");
    }
    assert_ne!(dark.embedded_text().hash(), lit.embedded_text().hash());
    Ok(())
}

#[test]
fn a_text_that_a_model_fails_on_keeps_no_other_waiting_once_its_batch_is_handed_in_one_by_one() -> Tested {
    let indexes = Indexes::new()?;
    let mut embedder = CountsWords::new("counts");
    embedder.fails_at = Some("dark");
    let mut filling = indexes.filling()?;
    let records = one_of_four_is_dark();
    sweep(&mut filling, &records)?;

    let failed = embed_the_next_two(&mut filling, &mut embedder, &records);
    assert!(matches!(failed, Err(FillingError::Embedding(NoVectors::Embedder(_)))), "{failed:?}");
    assert_eq!(indexes.vectors.records(), [], "nothing came of the batch");
    assert!(embed(&mut filling, &mut embedder, &records[..1]).is_err());
    embed(&mut filling, &mut embedder, &records[1..2])?;
    assert!(embed_the_next_two(&mut filling, &mut embedder, &records)?.is_empty(), "the next batch is without it");
    assert_eq!(indexes.vectors.records(), ["task-b", "task-c", "task-d"].map(held));
    assert_eq!(waits(&mut filling), ["a-comment"]);
    Ok(())
}

#[test]
fn an_edit_made_while_a_batch_is_embedded_leaves_its_record_waiting() -> Tested {
    let indexes = Indexes::new()?;
    let mut embedder = CountsWords::new("counts");
    let mut filling = indexes.filling()?;
    let batch = filling.batch(&[made_up::task("task-a", "Count the lanterns")])?;
    let made = batch.embed(&mut embedder)?;
    filling.hand_in(&changed(made_up::task("task-a", "Count the sails"), b"2"))?;
    filling.put(made)?;
    assert_eq!(indexes.vectors.records(), [], "what was made is of a text the record no longer has");
    assert_eq!(waits(&mut filling), ["task-a"]);
    Ok(())
}

#[test]
fn a_record_taken_out_while_its_batch_is_embedded_stays_out() -> Tested {
    let indexes = Indexes::new()?;
    let mut embedder = CountsWords::new("counts");
    let mut filling = indexes.filling()?;
    let comment = made_up::comment("comment-a", "Seven lanterns were dark");
    let made = filling.batch(&[comment])?.embed(&mut embedder)?;
    filling.hand_in(&made_up::deleted(comment))?;
    filling.put(made)?;
    assert_eq!(indexes.vectors.records(), []);
    assert_eq!(waits(&mut filling), NONE);
    Ok(())
}

#[test]
fn a_change_that_the_vector_index_failed_at_is_not_undone_by_a_batch_on_its_way() -> Tested {
    let indexes = Indexes::new()?;
    let mut embedder = CountsWords::new("counts");
    let mut filling = indexes.filling()?;
    let comment = made_up::comment("comment-a", "Seven lanterns were dark");
    let batch = filling.batch(&[made_up::task("task-a", "Count the lanterns"), comment])?;
    let made = batch.embed(&mut embedder)?;
    indexes.vectors.is_broken.set(true);
    for change in [changed(made_up::task("task-a", "Count the sails"), b"2"), made_up::deleted(comment)] {
        assert!(matches!(filling.hand_in(&change), Err(FillingError::VectorIndex(_))));
    }
    indexes.vectors.is_broken.set(false);
    filling.put(made)?;
    assert_eq!(indexes.vectors.records(), []);
    assert_eq!(waits(&mut filling), ["task-a"], "for its new text, and the deleted message not at all");
    Ok(())
}

#[test]
fn a_batch_whose_vectors_could_not_be_written_waits_on() -> Tested {
    let indexes = Indexes::new()?;
    let mut embedder = CountsWords::new("counts");
    let mut filling = indexes.filling()?;
    let task = made_up::task("task-a", "Count the lanterns");
    let made = filling.batch(&[task])?.embed(&mut embedder)?;
    indexes.vectors.is_broken.set(true);
    assert!(matches!(filling.put(made), Err(FillingError::VectorIndex(_))));
    indexes.vectors.is_broken.set(false);
    assert_eq!(waits(&mut filling), ["task-a"]);

    let made = filling.batch(&[task])?.embed(&mut embedder)?;
    indexes.vectors.breaks_after.set(Some(1));
    assert!(matches!(filling.put(made), Err(FillingError::VectorIndex(_))), "written, and not prepared");
    Ok(())
}

#[test]
fn a_record_moved_while_its_batch_is_embedded_is_put_under_its_new_project() -> Tested {
    let indexes = Indexes::new()?;
    let mut embedder = CountsWords::new("counts");
    let mut filling = indexes.filling()?;
    let task = made_up::task("task-a", "Count the lanterns");
    let made = filling.batch(&[task])?.embed(&mut embedder)?;
    filling.hand_in(&VersionedRecord { project: "project-b", ..changed(task, b"2") })?;
    filling.put(made)?;
    assert_eq!(indexes.near_lanterns("project-b")?, ["task-a"]);
    assert_eq!(indexes.near_lanterns(PROJECT)?, NONE);
    assert_eq!(waits(&mut filling), NONE);
    Ok(())
}

#[test]
fn a_text_that_gives_no_vector_is_marked_and_does_not_wait() -> Tested {
    let indexes = Indexes::new()?;
    let mut embedder = CountsWords::new("counts");
    let mut filling = indexes.filling()?;
    let empty = made_up::comment("comment-empty", " \n ");
    let unknown = made_up::comment("comment-unknown", "Nothing it knows");
    embed(&mut filling, &mut embedder, &[empty, unknown])?;
    assert_eq!(embedder.records_asked, ["Nothing it knows"], "an empty text is no model's to embed");
    let without = |record: &str| (record.to_owned(), false);
    assert_eq!(indexes.vectors.records(), [without("comment-empty"), without("comment-unknown")]);
    assert_eq!(waits(&mut filling), NONE);
    sweep(&mut filling, &[empty, unknown])?;
    assert_eq!(filling.waiting(), Some(0), "nor at the next sweep");

    embedder.gives_next = Some(Err(EmbedError::new("asked for nothing")));
    embed(&mut filling, &mut embedder, &[made_up::comment("comment-blank", "\n")])?;
    assert_eq!(filling.waiting(), Some(0), "a batch without a text asks no model");
    Ok(())
}

#[test]
fn the_vector_index_can_be_asked_while_a_batch_with_a_blank_text_is_embedded() -> Tested {
    let indexes = Indexes::new()?;
    let mut embedder = CountsWords::new("counts");
    let mut filling = indexes.filling()?;
    embed(&mut filling, &mut embedder, &[made_up::task("task-a", "Count the lanterns")])?;

    let batch = filling.batch(&[made_up::comment("a-comment", " "), made_up::task("task-b", "Oil the lanterns")])?;
    assert_eq!(
        indexes.vectors.records(),
        [("a-comment".to_owned(), false), held("task-a")],
        "the blank one is written"
    );
    assert_eq!(indexes.near_lanterns(PROJECT)?, ["task-a"], "before the model is asked for the other");
    filling.put(batch.embed(&mut embedder)?)?;
    assert_eq!(indexes.near_lanterns(PROJECT)?, ["task-a", "task-b"]);
    Ok(())
}

#[test]
fn a_batch_whose_blank_text_was_written_into_an_index_that_then_fails_ends_in_its_error() -> Tested {
    let indexes = Indexes::new()?;
    let mut filling = indexes.filling()?;
    // It finds nothing held for the comment, holds it, and fails as it is made ready.
    indexes.vectors.breaks_after.set(Some(2));
    let batch = filling.batch(&[made_up::comment("a-comment", " ")]);
    assert!(matches!(&batch, Err(FillingError::VectorIndex(_))), "{batch:?}");
    Ok(())
}

#[test]
fn an_embedder_that_fails_or_gives_too_few_vectors_or_numbers_is_refused_and_nothing_is_written() -> Tested {
    let indexes = Indexes::new()?;
    let mut embedder = CountsWords::new("counts");
    let mut filling = indexes.filling()?;
    let two = [made_up::task("task-a", "Count the lanterns"), made_up::task("task-b", "Mend the sails")];
    let good = || vec![1.0; 8];
    for given in [
        Ok(vec![good()]),
        Ok(vec![good(), good(), good()]),
        Ok(vec![good(), vec![1.0; 7]]),
        Err(EmbedError::new("the model stopped")),
    ] {
        let what = format!("{given:?}");
        embedder.gives_next = Some(given);
        let refused = embed(&mut filling, &mut embedder, &two);
        assert!(matches!(refused, Err(FillingError::Embedding(_))), "{what}: {refused:?}");
        assert_eq!(indexes.vectors.records(), [], "{what}");
        assert_eq!(waits(&mut filling).len(), 2, "{what}");
    }
    embed(&mut filling, &mut embedder, &two)?;
    assert_eq!(indexes.vectors.records(), [held("task-a"), held("task-b")]);
    Ok(())
}

#[test]
fn a_batch_that_was_on_its_way_as_the_vector_index_was_opened_for_another_model_is_refused() -> Tested {
    let mut indexes = Indexes::new()?;
    let task = made_up::task("task-a", "Count the lanterns");
    let made = indexes.filling()?.batch(&[task])?.embed(&mut CountsWords::new("counts"))?;
    indexes.vectors = ComparesAll::new("another");
    let mut filling = indexes.filling()?;
    filling.hand_in(&task)?;
    match filling.put(made) {
        Err(FillingError::AnotherModels { held, embedder }) => {
            assert_eq!((held.model.as_str(), embedder.model.as_str()), ("another", "counts"))
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(indexes.vectors.records(), []);
    assert_eq!(waits(&mut filling), ["task-a"], "for a vector of the other model");
    Ok(())
}

#[test]
fn an_embedder_of_another_fingerprint_does_not_fill_a_vector_index() -> Tested {
    let indexes = Indexes::new()?;
    let mut filling = indexes.filling()?;
    let mut other = CountsWords::new("another");
    let refused = embed(&mut filling, &mut other, &[made_up::task("task-a", "Count the lanterns")]);
    assert!(matches!(refused, Err(FillingError::AnotherModels { .. })), "{refused:?}");
    assert_eq!(other.records_asked, NONE, "it is not even asked");
    assert_eq!(indexes.vectors.records(), []);
    assert_eq!(waits(&mut filling).len(), 1);
    Ok(())
}
