//! An index behind the table: what of its errors is told to whom, and when it is let go and by whom.

use super::*;
use crate::keeping::search_index::made_up::{Tested, PROJECT};
use crate::likeness::vector_table::made_up::{model, nearest_to_sound, put_behind, task, ScratchTable, SOUND};
use crate::likeness::vector_table::{AsksTheTable, ModelInOrder};
use crate::made_up_modules::SharedIndex;
use fwd_core::search_contract::bounds::{CandidateBounds, SearchReach, SearchedKind};
use fwd_core::search_contract::modules::vector_index::RecordVector;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, Weak};

/// Both halves of the contract's suite, on a table with a made-up index behind it. A table that let its index go
/// would keep the filling half too, so each scenario ends with the index where it was.
mod with_an_index_behind_it {
    use super::*;

    fn on_a_table(made_by: &Fingerprint, scenario: &mut dyn FnMut(&mut VectorTable)) {
        let scratch = ScratchTable::new().expect("a folder of its own");
        let mut table = scratch.open(&ModelInOrder { fingerprint: made_by.clone(), ordinal: 1 });
        let index = SharedIndex::made_for(made_by.clone());
        put_behind(&mut table, &index).expect("an index for the same vectors");
        scenario(&mut table);
        assert_eq!((index.other_handles(), table.take_failure().map(|failure| failure.first.to_string())), (2, None));
    }

    fn filled(made_by: &Fingerprint, scenario: &mut dyn FnMut(&mut dyn FillVectorIndex)) {
        on_a_table(made_by, &mut |table| scenario(table));
    }

    fn asked(made_by: &Fingerprint, scenario: &mut dyn FnMut(&mut dyn FillVectorIndex, &dyn NearestVectors)) {
        on_a_table(made_by, &mut |table| {
            let asks = table.asks();
            scenario(table, &asks);
        });
    }

    fwd_core::vector_index_suite!(filling: filled, asking: asked);
}

const GONE: &str = "the disk is gone";

/// A table that holds two tasks, `task-a` the nearer to [`SOUND`], and the index behind it.
struct WithAnIndex {
    scratch: ScratchTable,
    table: VectorTable,
    index: SharedIndex,
    /// Dead once nothing is left that could ask the index.
    left: Weak<dyn NearestVectors + Send + Sync>,
}

impl WithAnIndex {
    fn new() -> Result<WithAnIndex, Box<dyn Error>> {
        let (scratch, mut table) = two_tasks()?;
        let index = holding_two_tasks()?;
        let left = put_behind(&mut table, &index)?;
        Ok(WithAnIndex { scratch, table, index, left })
    }
}

fn rows() -> Result<[RecordVector; 2], Box<dyn Error>> {
    Ok([task("task-a", &SOUND)?, task("task-b", &[1.0; 8])?])
}

fn two_tasks() -> Result<(ScratchTable, VectorTable), Box<dyn Error>> {
    let scratch = ScratchTable::new()?;
    let mut table = scratch.open(&model("counts", 1));
    table.put(&rows()?)?;
    Ok((scratch, table))
}

/// An index that is level with [`two_tasks`], and prepared.
fn holding_two_tasks() -> Result<SharedIndex, Box<dyn Error>> {
    let mut index = SharedIndex::new("counts");
    index.put(&rows()?)?;
    index.prepare()?;
    Ok(index)
}

/// Counts how often the table wakes whoever fills it.
fn count_wakes(table: &mut VectorTable) -> Arc<AtomicUsize> {
    let woken = Arc::new(AtomicUsize::new(0));
    let counts = Arc::clone(&woken);
    table.when_an_ask_fails(move || {
        counts.fetch_add(1, Ordering::SeqCst);
    });
    woken
}

fn assert_nothing_is_asked(asks: &AsksTheTable, when: &str) -> Tested {
    assert_eq!(asks.state()?.not_ready.as_deref(), Some(NOTHING_BEHIND_IT), "{when}");
    let refused = nearest_to_sound(asks);
    assert!(
        matches!(&refused, Err(VectorIndexError::NotReady(why)) if why == NOTHING_BEHIND_IT),
        "{when}: {refused:?}"
    );
    Ok(())
}

/// The sentence of the first failure, and how many came after it.
fn taken(table: &mut VectorTable) -> Option<(String, usize)> {
    table.take_failure().map(|failure| (failure.first.to_string(), failure.came_after))
}

#[test]
fn a_write_or_a_prepare_that_fails_in_the_index_is_no_error_and_lets_it_go_before_it_returns() -> Tested {
    type Call = fn(&mut VectorTable) -> Result<(), VectorIndexError>;
    let calls: [(&str, Call); 4] = [
        ("put", |table| table.put(&[task("task-c", &SOUND).expect("a sound row")])),
        ("change_facts", |table| table.change_facts("task-a", "project-b", SearchedKind::Task)),
        ("take_out", |table| table.take_out(&["task-a"])),
        ("prepare", |table| table.prepare()),
    ];
    for (name, call) in calls {
        let (alone, mut nothing_behind_it) = two_tasks()?;
        call(&mut nothing_behind_it)?;

        let mut one = WithAnIndex::new()?;
        let woken = count_wakes(&mut one.table);
        let written = one.index.written();
        one.index.fails_with(Some(GONE));
        call(&mut one.table)?;
        assert!(one.left.upgrade().is_none(), "{name}: nothing asks it any more");
        assert_eq!(one.index.other_handles(), 0, "{name}: and nothing fills it");
        assert_eq!(one.scratch.in_the_file()?, alone.in_the_file()?, "{name}: the table did what it was asked");

        one.index.fails_with(None);
        assert_nothing_is_asked(&one.table.asks(), name)?;
        one.table.put(&[task("task-d", &SOUND)?])?;
        one.table.prepare()?;
        assert_eq!(one.index.written(), written, "{name}: nothing more is written to it");
        assert_eq!(one.scratch.records()?.last().map(String::as_str), Some("task-d"), "{name}: the table goes on");
        assert_eq!(taken(&mut one.table), Some((GONE.to_owned(), 0)), "{name}");
        assert_eq!(woken.load(Ordering::SeqCst), 0, "{name}: whoever fills the table is at it already");
    }
    Ok(())
}

#[test]
fn an_error_of_the_table_itself_is_given_and_the_index_is_not_written() -> Tested {
    let mut one = WithAnIndex::new()?;
    let written = one.index.written();
    one.scratch.another_connection()?.execute_batch("ALTER TABLE vector RENAME TO elsewhere")?;
    assert!(one.table.put(&[task("task-c", &SOUND)?]).is_err());
    assert!(one.table.change_facts("task-a", "project-b", SearchedKind::Task).is_err());
    assert!(one.table.take_out(&["task-a"]).is_err());
    assert_eq!(one.index.written(), written);
    assert_eq!(taken(&mut one.table), None, "it is no failure of the index");
    assert_eq!(one.index.other_handles(), 2, "which stands");
    Ok(())
}

#[test]
fn an_ask_that_fails_gets_its_error_and_the_next_is_told_that_the_index_may_not_be_asked() -> Tested {
    type Ask = fn(&AsksTheTable) -> Result<(), VectorIndexError>;
    let asks_for: [(&str, Ask); 2] =
        [("the nearest", |asks| nearest_to_sound(asks).map(|_| ())), ("its state", |asks| asks.state().map(|_| ()))];
    for (name, ask) in asks_for {
        let mut one = WithAnIndex::new()?;
        // How often the table wakes whoever fills it, and whether that ask still had the index at any time.
        let woken = Arc::new(Mutex::new(Vec::new()));
        let (wakes, left) = (Arc::clone(&woken), one.left.clone());
        one.table.when_an_ask_fails(move || wakes.lock().expect("one ask at a time").push(left.upgrade().is_some()));
        let asks = one.table.asks();
        one.index.fails_with(Some(GONE));
        let failed = ask(&asks).map_err(|error| error.to_string());
        assert_eq!(failed, Err(GONE.to_owned()), "{name}");
        one.index.fails_with(None);
        assert_nothing_is_asked(&asks, name)?;
        assert_eq!(*woken.lock().map_err(|_| "one ask at a time")?, [false], "{name}: once, with its handle gone");

        assert!(one.left.upgrade().is_none(), "{name}: nothing asks it any more");
        assert_eq!(one.index.other_handles(), 1, "{name}: the half that is filled is not the ask's to drop");
        assert_eq!(taken(&mut one.table), Some((GONE.to_owned(), 0)), "{name}");
        assert_eq!(one.index.other_handles(), 0, "{name}: it goes as the failure is taken");
        assert_eq!(taken(&mut one.table), None, "{name}: a failure is taken once");
    }
    Ok(())
}

/// Whoever asked and whoever takes the failure both have the same case of the error, with what is behind it.
#[test]
fn an_index_that_lacks_room_or_is_refused_by_the_system_is_let_go_and_both_who_are_told_hear_which() -> Tested {
    type Case = (fn() -> VectorIndexError, fn(&VectorIndexError) -> bool);
    let cases: [Case; 2] = [
        (|| VectorIndexError::no_room(GONE, GONE), |error| matches!(error, VectorIndexError::NoRoom { .. })),
        (
            || VectorIndexError::refused_by_the_system(GONE, GONE),
            |error| matches!(error, VectorIndexError::RefusedByTheSystem { .. }),
        ),
    ];
    for (error, is_the_same_case) in cases {
        let is_told = |told: &VectorIndexError| {
            let cause = told.source().map(|cause| cause.to_string());
            assert!(is_the_same_case(told) && told.to_string() == error().to_string(), "{told:?}");
            assert_eq!(cause.as_deref(), Some(GONE), "{told:?}");
        };
        for it_is_an_ask in [true, false] {
            let mut one = WithAnIndex::new()?;
            let asks = one.table.asks();
            one.index.fails_by(error);
            if it_is_an_ask {
                is_told(&nearest_to_sound(&asks).err().ok_or("an index that fails gives no answer")?);
            } else {
                one.table.prepare()?;
            }
            assert_nothing_is_asked(&asks, GONE)?;
            is_told(&one.table.take_failure().ok_or("the failure waits to be taken")?.first);
        }
    }
    Ok(())
}

#[test]
fn an_ask_that_the_index_refuses_leaves_it_behind_the_table() -> Tested {
    let mut one = WithAnIndex::new()?;
    let woken = count_wakes(&mut one.table);
    let asks = one.table.asks();
    one.table.put(&[task("task-c", &SOUND)?])?;
    let refused = nearest_to_sound(&asks);
    assert!(matches!(refused, Err(VectorIndexError::NotReady(_))), "it was not prepared since: {refused:?}");
    one.table.prepare()?;
    let sound = rows()?[0].vector.clone().ok_or("a vector")?;
    let bounds = CandidateBounds::of(SearchReach::of(PROJECT));
    let refused = asks.nearest(&sound, &model("other", 1).fingerprint, bounds, &[]);
    assert!(matches!(refused, Err(VectorIndexError::AnotherModels { .. })), "{refused:?}");

    assert_eq!(nearest_to_sound(&asks)?, ["task-a", "task-c", "task-b"]);
    assert_eq!((taken(&mut one.table), woken.load(Ordering::SeqCst)), (None, 0));
    Ok(())
}

#[test]
fn a_query_with_another_count_of_numbers_is_refused_by_the_table_and_the_index_stands() -> Tested {
    let mut one = WithAnIndex::new()?;
    let asks = one.table.asks();
    let short = Vector::of(vec![1.0; 3])?.ok_or("a vector")?;
    let bounds = CandidateBounds::of(SearchReach::of(PROJECT));
    let refused = asks.nearest(&short, &model("counts", 1).fingerprint, bounds, &[]);
    let refused = refused.err().ok_or("three numbers are compared with eight")?.to_string();
    assert!(refused.contains("has 3 numbers"), "{refused}");
    let of_another = Fingerprint::of_model("other", "1", 3);
    let refused = asks.nearest(&short, &of_another, bounds, &[]);
    assert!(matches!(refused, Err(VectorIndexError::AnotherModels { .. })), "{refused:?}");

    assert_eq!(one.index.times_asked(), 0);
    assert_eq!(taken(&mut one.table), None);
    assert_eq!(nearest_to_sound(&asks)?, ["task-a", "task-b"]);
    Ok(())
}

#[test]
fn of_two_asks_that_fail_the_first_failure_is_kept_and_the_other_is_counted() -> Tested {
    let mut one = WithAnIndex::new()?;
    let woken = count_wakes(&mut one.table);
    let asks = one.table.asks();
    let (index, second) = (one.index.clone(), asks.clone());
    one.index.during_the_next_ask(move || {
        index.fails_with(Some("the first to fail"));
        assert!(nearest_to_sound(&second).is_err());
        index.fails_with(Some("the other"));
    });
    let failed = nearest_to_sound(&asks).map_err(|error| error.to_string());
    assert_eq!(failed, Err("the other".to_owned()), "each ask gets its own error");
    assert_eq!(taken(&mut one.table), Some(("the first to fail".to_owned(), 1)));
    assert_eq!(woken.load(Ordering::SeqCst), 1, "for the one that let the index go");
    Ok(())
}

#[test]
fn an_index_that_is_let_go_during_an_ask_is_kept_by_that_ask_until_it_ends_and_no_longer() -> Tested {
    let WithAnIndex { scratch: _scratch, table, index, left } = WithAnIndex::new()?;
    let asks = table.asks();
    let table = Arc::new(Mutex::new(table));
    let (filling, fails, still_left) = (Arc::clone(&table), index.clone(), left.clone());
    index.during_the_next_ask(move || {
        fails.fails_with(Some(GONE));
        let mut table = filling.lock().expect("nobody else fills it");
        table.prepare().expect("a failure of the index is no error");
        fails.fails_with(None);
        assert!(still_left.upgrade().is_some(), "the ask that is under way has it");
        assert!(matches!(nearest_to_sound(&table.asks()), Err(VectorIndexError::NotReady(_))));
    });
    assert_eq!(nearest_to_sound(&asks)?, ["task-a", "task-b"], "it is answered by the index it began on");
    assert!(left.upgrade().is_none());
    assert_eq!(index.other_handles(), 0);
    Ok(())
}

#[test]
fn an_ask_of_an_older_index_that_fails_leaves_the_newer_one_behind_the_table() -> Tested {
    let WithAnIndex { scratch: _scratch, mut table, index: older, left } = WithAnIndex::new()?;
    let woken = count_wakes(&mut table);
    let asks = table.asks();
    let newer = holding_two_tasks()?;
    let table = Arc::new(Mutex::new(table));
    let (filling, fails, put) = (Arc::clone(&table), older.clone(), newer.clone());
    older.during_the_next_ask(move || {
        let mut table = filling.lock().expect("nobody else fills it");
        put_behind(&mut table, &put).expect("an index for the same vectors");
        fails.fails_with(Some(GONE));
    });
    let failed = nearest_to_sound(&asks).map_err(|error| error.to_string());
    assert_eq!(failed, Err(GONE.to_owned()));
    assert!(left.upgrade().is_none(), "the older one is gone");
    assert_eq!(older.other_handles(), 0);

    assert_eq!(nearest_to_sound(&asks)?, ["task-a", "task-b"]);
    assert_eq!(newer.times_asked(), 1);
    let mut table = table.lock().map_err(|_| "nobody else fills it")?;
    assert_eq!(taken(&mut table), Some((GONE.to_owned(), 0)));
    assert_eq!(newer.other_handles(), 2, "both halves of the newer one stand");
    assert_eq!(woken.load(Ordering::SeqCst), 0);
    Ok(())
}

#[test]
fn an_index_of_another_models_vectors_is_refused_and_so_is_any_while_the_table_is_closed() -> Tested {
    let (_scratch, mut table) = two_tasks()?;
    let another = SharedIndex::new("other");
    match put_behind(&mut table, &another).map(|_| ()) {
        Err(VectorIndexError::AnotherModels { held, asked }) => {
            assert_eq!((held.model.as_str(), asked.model.as_str()), ("other", "counts"));
        }
        other => panic!("its vectors are not the table's: {other:?}"),
    }
    assert_eq!(another.other_handles(), 0);
    assert_nothing_is_asked(&table.asks(), "after another model's was refused")?;

    table.close(VectorIndexError::failed(GONE, GONE));
    let sound = holding_two_tasks()?;
    let refused = put_behind(&mut table, &sound).map(|_| ()).map_err(|error| error.to_string());
    assert!(refused.as_ref().is_err_and(|error| error.contains("was closed after an error")), "{refused:?}");
    assert_eq!(sound.other_handles(), 0);
    Ok(())
}

#[test]
fn a_table_that_is_closed_or_gone_lets_the_index_go() -> Tested {
    let mut closed = WithAnIndex::new()?;
    closed.table.close(VectorIndexError::failed(GONE, GONE));
    assert!(closed.left.upgrade().is_none());
    assert_eq!(closed.index.other_handles(), 0);
    closed.table.open_again().map_err(|why| why.to_string())?;
    assert_nothing_is_asked(&closed.table.asks(), "after it was opened again")?;

    let WithAnIndex { scratch: _scratch, table, index, left } = WithAnIndex::new()?;
    let asks = table.asks();
    drop(table);
    assert!(left.upgrade().is_none(), "though a handle of the table is left");
    assert_eq!(index.other_handles(), 0);
    assert!(nearest_to_sound(&asks).is_err());
    assert_eq!(index.times_asked(), 0);
    Ok(())
}

#[test]
fn the_vector_of_a_record_and_what_is_held_come_from_the_table_and_not_from_the_index() -> Tested {
    let mut one = WithAnIndex::new()?;
    let counts = model("counts", 1).fingerprint;
    one.index.take_out(&["task-a"])?;
    one.index.fails_with(Some(GONE));
    assert!(one.table.asks().vector_of("task-a", &counts)?.is_some());
    assert_eq!(one.table.held()?.len(), 2);
    assert!(one.table.held_for("task-a")?.is_some());
    assert_eq!(taken(&mut one.table), None, "the index was asked for none of them");
    Ok(())
}
