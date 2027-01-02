//! An index behind the table: what goes wrong in it has no record wait, a search is told of it, and whatever became
//! of it, it is brought level from the table and costs the model nothing.

use super::*;
use crate::likeness::vector_table::made_up::put_behind;
use crate::likeness::vector_table::Levelled;
use crate::made_up_modules::SharedIndex;

const GONE: &str = "the disk is gone";

#[test]
fn a_put_whose_index_fails_leaves_none_waiting_and_a_search_right_after_it_is_told() -> Tested {
    let (kept, index) = (Kept::new()?, SharedIndex::new("counts"));
    let mut table = kept.vectors.open(&model("counts", 1));
    put_behind(&mut table, &index)?;
    let asks = table.asks();
    let mut filling = kept.filling(table)?;
    let mut embedder = CountsWords::new("counts");
    sweep(&mut filling, &records())?;
    let made = filling.batch(&records())?.embed(&mut embedder)?;
    index.fails_with(Some(GONE));
    filling.put(made)?;

    assert_eq!(filling.waiting(), Some(0));
    assert_eq!(kept.vectors.records()?, RECORDS);
    let told = likeness_by(&mut embedder, &asks, filling.waiting())(&an_ask());
    assert_eq!(told.err(), Some(LikenessOff::VectorIndexNotReady));
    let failure = filling.vector_index_mut().take_failure().ok_or("the failure waits to be taken")?;
    assert_eq!((failure.first.to_string().as_str(), failure.came_after), (GONE, 0));
    Ok(())
}

/// Brings `index` level with `table` and puts it behind it, in the order in which whoever fills the table does.
fn bring_back(table: &mut VectorTable, mut index: SharedIndex) -> Result<Levelled, VectorIndexError> {
    let levelled = table.level_index(&mut index)?;
    index.prepare()?;
    put_behind(table, &index)?;
    Ok(levelled)
}

/// The records that a search gets as like lanterns.
fn like_lanterns(
    embedder: &mut CountsWords,
    asks: &dyn NearestVectors,
) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let found = likeness_by(embedder, asks, None)(&an_ask());
    Ok(found.map_err(|off| format!("likeness is off: {off:?}"))?.plain)
}

const EVERY_ONE_IS_LEVEL: Levelled = Levelled::Level { put: 0, changed: 0, taken_out: 0, damaged: 0 };

/// What an index that holds nothing lacks of [`records`].
const EVERY_ONE_IS_PUT: Levelled = Levelled::Level { put: 3, changed: 0, taken_out: 0, damaged: 0 };

#[test]
fn an_index_that_failed_is_brought_back_with_no_call_to_the_model_and_the_records_are_found() -> Tested {
    type Work = fn(&mut Filling<VectorTable>, &mut CountsWords) -> Result<(), FillingError>;
    let one_more_to_put = Levelled::Level { put: 1, changed: 0, taken_out: 0, damaged: 0 };
    let one_to_take_out = Levelled::Level { put: 0, changed: 0, taken_out: 1, damaged: 0 };
    let cases: [(&str, Work, Levelled, &[&str]); 3] = [
        (
            "a put",
            |filling, embedder| embed(filling, embedder, &[made_up::task("task-c", "Light the lanterns")]),
            one_more_to_put,
            &["task-a", "task-c", "task-b"],
        ),
        (
            "a removal",
            |filling, _| filling.hand_in(&made_up::deleted(made_up::comment("comment-blank", ""))).map(|_| ()),
            one_to_take_out,
            &["task-a", "task-b"],
        ),
        (
            "a prepare",
            |filling, _| Ok(filling.vector_index_mut().prepare()?),
            EVERY_ONE_IS_LEVEL,
            &["task-a", "task-b"],
        ),
    ];
    for (name, work, lacks, found) in cases {
        let counts = model("counts", 1);
        let (kept, index) = (Kept::with_the_vectors_of(&counts)?, SharedIndex::new("counts"));
        let mut table = kept.vectors.open(&counts);
        assert_eq!(bring_back(&mut table, index.clone())?, EVERY_ONE_IS_PUT);
        let asks = table.asks();
        let mut filling = kept.filling(table)?;
        sweep(&mut filling, &records())?;
        let mut embedder = CountsWords::new("counts");

        index.fails_with(Some(GONE));
        work(&mut filling, &mut embedder)?;
        let texts = embedder.records_asked.len();
        assert!(like_lanterns(&mut embedder, &asks).is_err(), "{name}");
        assert!(filling.vector_index_mut().take_failure().is_some(), "{name}");

        let table = filling.vector_index_mut();
        let levelled = bring_back(table, index.opened_anew()).map_err(|error| format!("{name}: {error}"))?;
        assert_eq!(levelled, lacks, "{name}: what the index did not do is done");
        assert_eq!(like_lanterns(&mut embedder, &asks)?, found, "{name}");
        assert_eq!(filling.waiting(), Some(0), "{name}");
        assert_eq!(embedder.records_asked.len(), texts, "{name}: no text goes to the model again");
    }
    Ok(())
}

#[test]
fn what_broke_off_between_the_table_and_the_index_is_whole_after_the_next_opening() -> Tested {
    let counts = model("counts", 1);
    let (kept, index) = (Kept::with_the_vectors_of(&counts)?, SharedIndex::new("counts"));
    assert_eq!(bring_back(&mut kept.vectors.open(&counts), index.clone())?, EVERY_ONE_IS_PUT);

    // Of what follows the table hears and the index does not.
    let [task_a, _, blank] = records();
    let moved = VersionedRecord { project: "project-b", ..changed(task_a, b"2") };
    let now = [moved, made_up::task("task-c", "Light the lanterns"), blank];
    let mut embedder = CountsWords::new("counts");
    let mut filling = kept.filling(kept.vectors.open(&counts))?;
    sweep(&mut filling, &now)?;
    embed(&mut filling, &mut embedder, &now)?;
    drop(filling);

    let mut table = kept.vectors.open(&counts);
    let index = index.opened_anew();
    let levelled = bring_back(&mut table, index.clone())?;
    assert_eq!(levelled, Levelled::Level { put: 1, changed: 1, taken_out: 1, damaged: 0 });
    assert_eq!(index.records(), [("comment-blank".to_owned(), false), held("task-a"), held("task-c")]);
    let asks = table.asks();
    assert_eq!(like_lanterns(&mut embedder, &asks)?, ["task-c"], "the other has left the project");
    let mut filling = kept.filling(table)?;
    sweep(&mut filling, &now)?;
    assert_eq!(filling.waiting(), Some(0));
    assert_eq!(embedder.records_asked.len(), 1, "for the one new text, and for nothing else");
    Ok(())
}

#[test]
fn an_ask_finds_a_record_that_moved_with_a_new_text_no_more_under_the_project_it_left() -> Tested {
    let moved = VersionedRecord { project: "project-b", ..made_up::task("task-a", "Trim the lanterns") };
    let moved = changed(moved, b"2");
    let [_, task_b, blank] = records();
    for by_a_sweep in [false, true] {
        let counts = model("counts", 1);
        let kept = Kept::with_the_vectors_of(&counts)?;
        let mut table = kept.vectors.open(&counts);
        assert_eq!(bring_back(&mut table, SharedIndex::new("counts"))?, EVERY_ONE_IS_PUT);
        let (asks, mut filling) = (table.asks(), kept.filling(table)?);
        if by_a_sweep {
            sweep(&mut filling, &[moved, task_b, blank])?;
        } else {
            filling.hand_in(&moved)?;
        }
        let mut embedder = CountsWords::new("counts");
        assert_eq!(like_lanterns(&mut embedder, &asks)?, ["task-b"], "by a sweep: {by_a_sweep}");
        let there = LikenessAsk { project: "project-b".to_owned(), ..an_ask() };
        let found = likeness_by(&mut embedder, &asks, None)(&there).map_err(|off| format!("{off:?}"))?;
        assert_eq!(found.plain, ["task-a"], "by a sweep: {by_a_sweep}");
        assert_eq!(waits(&mut filling), ["task-a"], "by a sweep: {by_a_sweep}");
    }
    Ok(())
}

#[test]
fn an_index_that_was_emptied_and_another_in_its_place_are_filled_with_no_call_to_the_model() -> Tested {
    let counts = model("counts", 1);
    let kept = Kept::with_the_vectors_of(&counts)?;
    let mut table = kept.vectors.open(&counts);
    let asks = table.asks();
    let mut embedder = CountsWords::new("counts");

    let emptied = SharedIndex::new("counts");
    assert_eq!(bring_back(&mut table, emptied.clone())?, EVERY_ONE_IS_PUT);
    assert_eq!(like_lanterns(&mut embedder, &asks)?, ["task-a", "task-b"]);

    let another = SharedIndex::new("counts");
    assert_eq!(bring_back(&mut table, another.clone())?, EVERY_ONE_IS_PUT);
    assert_eq!(emptied.other_handles(), 0, "the one before is let go");
    let asked_before = another.times_asked();
    assert_eq!(like_lanterns(&mut embedder, &asks)?, ["task-a", "task-b"]);
    assert!(another.times_asked() > asked_before, "the one in its place answers");

    let mut filling = kept.filling(table)?;
    sweep(&mut filling, &records())?;
    assert_eq!(filling.waiting(), Some(0));
    assert_eq!(embedder.records_asked, NONE);
    Ok(())
}
