//! An index that is brought level with the table: what is written into it, whose failure is told how, and that no
//! search gets to it before it is level.

use super::*;
use crate::keeping::search_index::made_up::Tested;
use crate::likeness::vector_table::made_up::{model, nearest_to_sound, put_behind, task, ScratchTable, SOUND};
use crate::likeness::vector_table::AsksTheTable;
use crate::made_up_modules::{SharedIndex, Written};
use fwd_core::search_contract::bounds::SearchedKind;
use fwd_core::search_contract::modules::embedded_text::TextHash;
use fwd_core::search_contract::modules::vector_index::NearestVectors;
use std::error::Error;
use std::sync::{Arc, Mutex};

/// How far the likeness of a vector to itself may be from 1 once it was read from the table: each number may differ
/// from the one that was put in its last bit.
const READ_BACK_WITHIN: f32 = 1e-6;

const NOTHING_TO_DO: Levelled = Levelled::Level { put: 0, changed: 0, taken_out: 0, damaged: 0 };

fn table_of(rows: &[RecordVector]) -> Result<(ScratchTable, VectorTable), Box<dyn Error>> {
    let scratch = ScratchTable::new()?;
    let mut table = scratch.open(&model("counts", 1));
    table.put(rows)?;
    Ok((scratch, table))
}

/// An index that was opened holding `rows`.
fn index_of(rows: &[RecordVector]) -> Result<SharedIndex, VectorIndexError> {
    let mut index = SharedIndex::new("counts");
    index.put(rows)?;
    Ok(index.opened_anew())
}

/// `row` with other facts, as `change` makes them.
fn but(row: &RecordVector, change: impl FnOnce(&mut VectorFacts)) -> RecordVector {
    let mut row = row.clone();
    change(&mut row.facts);
    row
}

/// The ids in `written`, by id, each as often as a call was given it.
fn records_in(written: Vec<Written>) -> Vec<String> {
    let mut records: Vec<String> = written
        .into_iter()
        .flat_map(|call| match call {
            Written::Put(records) | Written::TookOut(records) => records,
            Written::ChangedFacts(record) => vec![record],
            Written::Prepared => vec!["it was prepared".to_owned()],
        })
        .collect();
    records.sort();
    records
}

fn by_record(mut held: Vec<VectorFacts>) -> Vec<VectorFacts> {
    held.sort_by(|a, b| a.record.cmp(&b.record));
    held
}

fn assert_may_not_be_asked(asks: &AsksTheTable, when: &str) -> Tested {
    assert!(asks.state()?.not_ready.is_some(), "{when}");
    let refused = nearest_to_sound(asks);
    assert!(matches!(refused, Err(VectorIndexError::NotReady(_))), "{when}: {refused:?}");
    Ok(())
}

#[test]
fn each_record_is_handled_once_at_the_most_and_one_that_is_level_not_at_all() -> Tested {
    let [edited, level, missing, moved, of_another_kind, too_many] =
        ["task-edited", "task-level", "task-missing", "task-moved", "task-of-another-kind", "task-too-many"]
            .map(|record| task(record, &SOUND));
    let (edited, level, moved) = (edited?, level?, moved?);
    let of_another_kind = but(&of_another_kind?, |facts| facts.kind = SearchedKind::Decision);
    let blank = task("task-blank", &[0.0; 8])?;
    assert_eq!(blank.vector, None);
    let mut index = index_of(&[
        blank.clone(),
        RecordVector {
            vector: task("task-edited", &[1.0; 8])?.vector,
            ..but(&edited, |facts| facts.text_hash = TextHash([4; 32]))
        },
        level.clone(),
        but(&moved, |facts| facts.project = "project-b".to_owned()),
        but(&of_another_kind, |facts| facts.kind = SearchedKind::Task),
        too_many?,
    ])?;
    let (_scratch, mut table) = table_of(&[blank, edited.clone(), level, missing?, moved, of_another_kind])?;

    assert_eq!(table.level_index(&mut index)?, Levelled::Level { put: 2, changed: 2, taken_out: 1, damaged: 0 });
    let handled = ["task-edited", "task-missing", "task-moved", "task-of-another-kind", "task-too-many"];
    assert_eq!(records_in(index.written()), handled);
    assert_eq!(by_record(index.held()?), by_record(table.held()?));
    let of_edited = index.vector_of("task-edited", &model("counts", 1).fingerprint)?.ok_or("a vector")?;
    assert!((of_edited.likeness(&edited.vector.ok_or("a vector")?) - 1.0).abs() < READ_BACK_WITHIN);

    let written = index.written();
    assert_eq!(table.level_index(&mut index)?, NOTHING_TO_DO);
    assert_eq!(index.written(), written, "no call writes a second time");
    Ok(())
}

#[test]
fn more_records_than_are_put_at_once_are_all_put() -> Tested {
    let rows = (0..7).map(|n| task(&format!("task-{n}"), &SOUND)).collect::<Result<Vec<_>, _>>()?;
    let (_scratch, mut table) = table_of(&rows)?;
    let mut index = SharedIndex::new("counts");
    let levelled = table.level_in_parts_of(3, &mut index)?;
    assert_eq!(levelled, Levelled::Level { put: 7, changed: 0, taken_out: 0, damaged: 0 });
    let put: Vec<usize> = index
        .written()
        .iter()
        .map(|call| match call {
            Written::Put(records) => records.len(),
            other => panic!("there is nothing but rows to put: {other:?}"),
        })
        .collect();
    assert_eq!(put, [3, 3, 1]);
    assert_eq!(by_record(index.held()?), by_record(table.held()?));
    Ok(())
}

#[test]
fn an_index_that_fails_on_the_way_is_not_put_behind_the_table_and_a_new_try_ends_well() -> Tested {
    let (a, b, gone) = (task("task-a", &SOUND)?, task("task-b", &[1.0; 8])?, task("task-gone", &SOUND)?);
    let held = [but(&b, |facts| facts.project = "project-b".to_owned()), gone];
    // Its four calls: what it holds, one removal, one change of facts and one put.
    for answered in 0..4 {
        let (_scratch, mut table) = table_of(&[a.clone(), b.clone()])?;
        let mut index = index_of(&held)?;
        index.breaks_after(answered);
        assert_eq!(table.level_index(&mut index)?, Levelled::IndexFailed, "{answered}");
        assert_may_not_be_asked(&table.asks(), "after it failed")?;
        let failure = table.take_failure().ok_or("the failure waits to be taken")?;
        assert_eq!((failure.first.to_string().as_str(), failure.came_after), ("the vector index could not be read", 0));

        let mut again = index.opened_anew();
        assert!(matches!(table.level_index(&mut again)?, Levelled::Level { .. }), "{answered}");
        again.prepare()?;
        put_behind(&mut table, &again)?;
        assert_eq!(nearest_to_sound(&table.asks())?, ["task-a", "task-b"], "{answered}");
        assert!(table.take_failure().is_none(), "{answered}");
    }
    Ok(())
}

#[test]
fn an_index_of_another_model_is_refused_and_an_error_of_the_table_is_none_of_the_index() -> Tested {
    let (scratch, mut table) = table_of(&[task("task-a", &SOUND)?])?;
    let mut another = SharedIndex::new("other");
    let refused = table.level_index(&mut another);
    assert!(matches!(refused, Err(VectorIndexError::AnotherModels { .. })), "{refused:?}");

    let mut index = SharedIndex::new("counts");
    let elsewhere = scratch.another_connection()?;
    elsewhere.execute_batch("ALTER TABLE vector RENAME TO elsewhere")?;
    assert!(table.level_index(&mut index).is_err(), "the table cannot be read");
    elsewhere.execute_batch("ALTER TABLE elsewhere RENAME TO vector")?;
    table.close(VectorIndexError::failed("the disk is gone", "gone"));
    assert!(table.level_index(&mut index).is_err(), "the table is closed");

    assert!(table.take_failure().is_none());
    assert_eq!((another.written(), index.written()), (vec![], vec![]));
    Ok(())
}

/// Damages the numbers of `record` in the file, as a disk may while the table is open. The facts stand.
fn damage_the_numbers_of(scratch: &ScratchTable, record: &str) -> Tested {
    let damaged = "UPDATE vector SET numbers = x'00' WHERE record = ?1";
    assert_eq!(scratch.another_connection()?.execute(damaged, [record])?, 1);
    Ok(())
}

#[test]
fn a_record_whose_numbers_were_damaged_after_the_opening_is_not_put_and_is_counted() -> Tested {
    let (scratch, mut table) = table_of(&[task("task-a", &SOUND)?, task("task-b", &SOUND)?])?;
    damage_the_numbers_of(&scratch, "task-a")?;
    let mut index = SharedIndex::new("counts");
    assert_eq!(table.level_index(&mut index)?, Levelled::Level { put: 1, changed: 0, taken_out: 0, damaged: 1 });
    assert_eq!(index.records(), [("task-b".to_owned(), true)]);
    Ok(())
}

#[test]
fn a_vector_that_was_made_again_for_a_damaged_row_of_the_same_text_gets_into_the_index() -> Tested {
    let rows = [task("task-a", &SOUND)?, task("task-b", &SOUND)?];
    let (scratch, mut table) = table_of(&rows)?;
    damage_the_numbers_of(&scratch, "task-a")?;
    let mut index = SharedIndex::new("counts");
    assert!(matches!(table.level_index(&mut index)?, Levelled::Level { .. }));

    // The next opening drops the row, and the record gets its vector while no index stands behind the table.
    drop(table);
    let mut table = scratch.open(&model("counts", 1));
    assert_eq!(table.opening().map_err(|why| why.to_string())?.rows_dropped, 1);
    table.put(&rows[..1])?;
    let mut index = index.opened_anew();
    assert_eq!(table.level_index(&mut index)?, Levelled::Level { put: 1, changed: 0, taken_out: 0, damaged: 0 });
    assert_eq!(index.records(), [("task-a".to_owned(), true), ("task-b".to_owned(), true)]);
    Ok(())
}

#[test]
fn an_older_vector_of_a_record_whose_numbers_are_damaged_is_taken_out_of_the_index() -> Tested {
    let row = task("task-a", &SOUND)?;
    let older = but(&row, |facts| {
        (facts.text_hash, facts.project) = (TextHash([4; 32]), "project-b".to_owned());
    });
    let (scratch, mut table) = table_of(&[row])?;
    damage_the_numbers_of(&scratch, "task-a")?;
    let mut index = index_of(&[older])?;
    assert_eq!(table.level_index(&mut index)?, Levelled::Level { put: 0, changed: 0, taken_out: 0, damaged: 1 });
    assert_eq!(index.records(), [], "the table has no vector of it, and it may have left the project");
    Ok(())
}

#[test]
fn no_search_gets_to_an_index_that_is_brought_back_before_it_is_level_and_the_old_one_is_gone_before() -> Tested {
    let (_scratch, mut table) = table_of(&[task("task-a", &SOUND)?, task("task-b", &[1.0; 8])?])?;
    let mut old = SharedIndex::new("counts");
    assert!(matches!(table.level_index(&mut old)?, Levelled::Level { .. }));
    old.prepare()?;
    let left = put_behind(&mut table, &old)?;
    let asks = table.asks();
    let table = Arc::new(Mutex::new(table));

    // A search is under way on the old index as a write fails in it.
    let (filling, fails, still_left) = (Arc::clone(&table), old.clone(), left.clone());
    old.during_the_next_ask(move || {
        let mut table = filling.lock().expect("nobody else fills it");
        fails.fails_with(Some("the disk is gone"));
        table.put(&[task("task-c", &SOUND).expect("a sound row")]).expect("the table holds it");
        fails.fails_with(None);
        assert!(still_left.upgrade().is_some(), "that search still has it");
        assert_may_not_be_asked(&table.asks(), "once it is let go").expect("a state");
    });
    assert_eq!(nearest_to_sound(&asks)?, ["task-a", "task-b"]);

    let mut table = table.lock().map_err(|_| "nobody else fills it")?;
    assert!(table.take_failure().is_some());
    assert!(left.upgrade().is_none(), "nothing asks the old one any more");
    assert_eq!(old.other_handles(), 0, "and nothing fills it, so it may be opened anew");
    assert_may_not_be_asked(&asks, "once the old one is gone")?;
    let mut new = old.opened_anew();
    assert_may_not_be_asked(&asks, "once it is opened anew")?;
    assert_eq!(table.level_index(&mut new)?, Levelled::Level { put: 1, changed: 0, taken_out: 0, damaged: 0 });
    assert_may_not_be_asked(&asks, "once it is level")?;
    new.prepare()?;
    assert_may_not_be_asked(&asks, "once it is prepared")?;
    assert_eq!(new.times_asked(), 0);
    put_behind(&mut table, &new)?;
    assert_eq!(nearest_to_sound(&asks)?, ["task-a", "task-c", "task-b"]);
    assert_eq!(new.times_asked(), 1);
    Ok(())
}
