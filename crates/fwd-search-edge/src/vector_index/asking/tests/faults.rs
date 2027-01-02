//! What an ask comes to that meets a fault of the database, which a test stages, and what the asks beside it come to.

use super::*;
use crate::database::staged::{at_next, hold_at_next, Call, Happens, Place};
use crate::made_up::{
    says_the_staged_fault, says_the_staged_refusal, says_the_staged_want_of_room, without_a_vector, LONG_ENOUGH,
};
use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// A call that asks the database, with the place where it does.
type Ask = (Call, fn(&AskedIndex) -> Result<(), VectorIndexError>);
const NEAREST: Ask = (Call::Ask, |asked| nearest(asked, bounds(None, EVERY_KIND), &[]).map(drop));
const VECTOR_OF: Ask = (Call::Read, |asked| asked.vector_of("task-0000", &made_by()).map(drop));
const READ_BACK: Ask = (Call::Read, |asked| asked.read_back(&["task-0000"], &made_by()).map(drop));

const EVERY_ASK: [Ask; 3] = [NEAREST, VECTOR_OF, READ_BACK];
/// To read vectors back does not end at an error of the database of one of them (`read_back.rs`).
const ASKS_THAT_END_AT_ANY_ERROR: [Ask; 2] = [NEAREST, VECTOR_OF];

fn with_three_tasks(folder: &Path) -> Result<Opened, Box<dyn Error>> {
    let mut opened = opened_in(folder)?;
    opened.filled.put(&tasks(0..3))?;
    Ok(opened)
}

/// Whether an ask was refused because the index is closed.
fn is_told_that_it_is_closed<T>(came_to: Result<T, VectorIndexError>) -> bool {
    matches!(came_to, Err(VectorIndexError::NotReady(why)) if why == CLOSED)
}

#[test]
fn after_a_panic_in_an_ask_the_index_is_not_ready_until_it_is_opened_anew() -> Checked {
    for (call, ask) in EVERY_ASK {
        let folder = MadeUpFolder::new()?;
        let Opened { mut filled, asked } = with_three_tasks(folder.path())?;
        at_next(folder.path(), Place::Before(call), Happens::Panics);
        assert!(says_the_staged_fault(ask(&asked)), "{call:?}");
        assert_eq!(asked.state()?.not_ready.as_deref(), Some(CLOSED));
        for (_, ask) in EVERY_ASK {
            assert!(is_told_that_it_is_closed(ask(&asked)), "{call:?}");
        }
        assert!(matches!(filled.put(&tasks(3..4)), Err(VectorIndexError::Failed { .. })), "{call:?}");
        drop((filled, asked));
        let again = with_three_tasks(folder.path())?;
        assert_eq!(nearest(&again.asked, bounds(None, EVERY_KIND), &[])?.in_reach, 3);
    }
    Ok(())
}

/// Whoever comes to the lock before the one that is about to close the index finds the store still there.
#[test]
fn nothing_gets_in_between_a_panic_in_an_ask_and_the_closing() -> Checked {
    let folder = MadeUpFolder::new()?;
    let Opened { mut filled, asked } = with_three_tasks(folder.path())?;
    std::thread::scope(|threads| {
        at_next(folder.path(), Place::Before(Call::Ask), Happens::Panics);
        let hold = hold_at_next(folder.path(), Place::Closing);
        let panics = threads.spawn(|| nearest(&asked, bounds(None, EVERY_KIND), &[]));
        assert!(hold.is_reached_within(LONG_ENOUGH));
        assert_eq!(asked.state()?.not_ready.as_deref(), Some(CLOSED));
        for (call, ask) in EVERY_ASK {
            assert!(is_told_that_it_is_closed(ask(&asked)), "{call:?}");
        }
        assert!(matches!(filled.put(&tasks(3..4)), Err(VectorIndexError::Failed { cause: None, .. })));
        assert!(filled.held().is_err());
        drop(hold);
        assert!(says_the_staged_fault(panics.join().expect("a panic of the database ends no thread")));
        Ok(())
    })
}

/// Whether a write comes to wait, in no longer than `at_most`, for the lock that an ask has. Nobody else gets the lock
/// from then on, not even beside the ask.
fn a_write_waits_within(at_most: Duration, asked: &AskedIndex) -> bool {
    let began = Instant::now();
    while asked.index.kept.try_read().is_ok() {
        if began.elapsed() > at_most {
            return false;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    true
}

#[test]
fn an_ask_under_way_as_a_write_begins_that_fails_is_answered_by_what_was_held_before_it() -> Checked {
    let folder = MadeUpFolder::new()?;
    let Opened { mut filled, asked } = with_three_tasks(folder.path())?;
    // The database has taken the record in by then.
    at_next(folder.path(), Place::Before(Call::Flush), Happens::Fails);
    std::thread::scope(|threads| {
        let hold = hold_at_next(folder.path(), Place::Before(Call::Ask));
        let ask = threads.spawn(|| nearest(&asked, bounds(None, EVERY_KIND), &[]));
        assert!(hold.is_reached_within(LONG_ENOUGH));
        assert!(asked.index.kept.try_write().is_err(), "the ask has the lock until it is answered");
        let put = threads.spawn(|| filled.put(&tasks(3..4)));
        assert!(a_write_waits_within(LONG_ENOUGH, &asked));
        drop(hold);
        let found = ask.join().expect("an ask does not panic")?;
        assert_eq!((found.candidates.len(), found.in_reach), (3, 3));
        assert!(says_the_staged_fault(put.join().expect("a put does not panic")));
        Ok::<(), Box<dyn Error>>(())
    })?;
    assert!(is_told_that_it_is_closed(nearest(&asked, bounds(None, EVERY_KIND), &[])));
    Ok(())
}

/// The vectors of a list go in first. That of a record which comes without one goes out after them, and this fails.
#[test]
fn an_ask_that_comes_beside_a_write_that_fails_half_way_is_refused_and_sees_nothing_of_it() -> Checked {
    let folder = MadeUpFolder::new()?;
    let Opened { mut filled, asked } = with_three_tasks(folder.path())?;
    let rows = [tasks(3..13), vec![without_a_vector("task-0000", HERE, Task)]].concat();
    std::thread::scope(|threads| {
        let hold = hold_at_next(folder.path(), Place::Before(Call::Put));
        let put = threads.spawn(|| filled.put(&rows));
        assert!(hold.is_reached_within(LONG_ENOUGH));
        at_next(folder.path(), Place::Before(Call::TakeOut), Happens::Fails);
        let ask = threads.spawn(|| nearest(&asked, bounds(None, EVERY_KIND), &[]));
        drop(hold);
        let came_to = ask.join().expect("an ask does not panic");
        assert!(is_told_that_it_is_closed(came_to));
        assert!(says_the_staged_fault(put.join().expect("a put does not panic")));
        Ok(())
    })
}

/// A building does not hold searches off, so one can be under way when it fails, and others can come before the index
/// is closed.
#[test]
fn an_ask_under_way_as_a_building_fails_is_answered_and_one_that_comes_later_is_refused() -> Checked {
    let folder = MadeUpFolder::new()?;
    let Opened { mut filled, asked } = opened_in(folder.path())?;
    filled.put(&tasks(0..300))?;
    filled.prepare()?;
    // Enough that it is due to be built again, and no more than may wait while it is asked.
    filled.put(&tasks(300..556))?;
    let ask = || nearest(&asked, bounds(None, EVERY_KIND), &[]);
    std::thread::scope(|threads| {
        let hold = hold_at_next(folder.path(), Place::Before(Call::Ask));
        let under_way = threads.spawn(ask);
        assert!(hold.is_reached_within(LONG_ENOUGH));
        at_next(folder.path(), Place::Built, Happens::Fails);
        let closing = hold_at_next(folder.path(), Place::Closing);
        let building = threads.spawn(|| filled.prepare());
        assert!(closing.is_reached_within(LONG_ENOUGH));
        assert!(is_told_that_it_is_closed(ask()));
        drop((hold, closing));
        let found = under_way.join().expect("an ask does not panic")?;
        assert_eq!((found.candidates.len(), found.in_reach), (50, 556));
        assert!(says_the_staged_fault(building.join().expect("a building does not panic")));
        Ok::<(), Box<dyn Error>>(())
    })?;
    assert!(is_told_that_it_is_closed(ask()));
    Ok(())
}

/// The store that it was to go on with is as the panic left it, though nobody asks that any more.
#[test]
fn a_building_goes_no_further_once_an_ask_beside_it_panicked() -> Checked {
    for (stands_at, comes_next) in
        [(Place::Built, Place::Before(Call::Flush)), (Place::Before(Call::Flush), Place::Before(Call::Read))]
    {
        let folder = MadeUpFolder::new()?;
        let Opened { mut filled, asked } = opened_in(folder.path())?;
        filled.put(&tasks(0..300))?;
        filled.prepare()?;
        // Enough that it is due to be built again, and no more than may wait while it is asked.
        filled.put(&tasks(300..556))?;
        std::thread::scope(|threads| {
            let hold = hold_at_next(folder.path(), stands_at);
            let building = threads.spawn(|| filled.prepare());
            assert!(hold.is_reached_within(LONG_ENOUGH));
            at_next(folder.path(), Place::Before(Call::Ask), Happens::Panics);
            assert!(says_the_staged_fault(nearest(&asked, bounds(None, EVERY_KIND), &[])));
            // The building would meet this if it went on.
            at_next(folder.path(), comes_next, Happens::Fails);
            drop(hold);
            let came_to = building.join().expect("a building does not panic");
            let is_closed =
                matches!(&came_to, Err(VectorIndexError::Failed { what, cause: None }) if what.contains(CLOSED));
            assert!(is_closed, "from {stands_at:?} on it came to {came_to:?}");
        });
    }
    Ok(())
}

#[test]
fn an_ask_that_fails_is_an_error_and_the_next_one_is_answered() -> Checked {
    let folder = MadeUpFolder::new()?;
    let Opened { filled, asked } = with_three_tasks(folder.path())?;
    for (call, ask) in ASKS_THAT_END_AT_ANY_ERROR {
        at_next(folder.path(), Place::Before(call), Happens::Fails);
        assert!(says_the_staged_fault(ask(&asked)), "{call:?}");
        at_next(folder.path(), Place::Before(call), Happens::FindsNoRoom);
        assert!(says_the_staged_want_of_room(ask(&asked)), "{call:?}");
        at_next(folder.path(), Place::Before(call), Happens::HasNoRight);
        assert!(says_the_staged_refusal(ask(&asked)), "{call:?}");
        assert_eq!(asked.state()?.not_ready, None);
        ask(&asked)?;
    }
    assert_eq!(filled.held()?.len(), 3);
    Ok(())
}

#[test]
fn the_database_is_not_asked_where_an_ask_is_refused_or_nothing_is_in_reach() -> Checked {
    let folder = MadeUpFolder::new()?;
    let Opened { mut filled, asked } = with_three_tasks(folder.path())?;
    let everything = bounds(None, EVERY_KIND);
    for (call, _) in ASKS_THAT_END_AT_ANY_ERROR {
        at_next(folder.path(), Place::Before(call), Happens::Fails);
    }

    let longer = a_vector(NUMBERS + 1, 0).ok_or("it has numbers")?;
    let refused = asked.nearest(&longer, &made_by(), everything, &[]);
    let Err(VectorIndexError::Failed { what, cause: None }) = refused else { return Err("it was asked".into()) };
    assert!(what.contains("has 9 numbers") && what.contains(&made_by().to_string()), "{what}");

    let another = Fingerprint::of_model("another", "1", NUMBERS);
    let refused = asked.nearest(&the_query(), &another, everything, &[]);
    assert!(matches!(refused, Err(VectorIndexError::AnotherModels { .. })));
    assert!(matches!(asked.vector_of("task-0000", &another), Err(VectorIndexError::AnotherModels { .. })));

    let nothing = Nearest { candidates: Vec::new(), in_reach: 0 };
    assert_eq!(nearest(&asked, bounds(None, &[]), &[])?, nothing);
    assert_eq!(nearest(&asked, bounds(Some("project-c"), EVERY_KIND), &[])?, nothing);
    assert_eq!(nearest(&asked, everything, &["task-0000", "task-0001", "task-0002"])?, nothing);
    assert_eq!(asked.vector_of("not held", &made_by())?, None);

    // Nothing met the staged faults until now, and no refusal closed the index.
    for (call, ask) in ASKS_THAT_END_AT_ANY_ERROR {
        assert!(says_the_staged_fault(ask(&asked)), "{call:?}");
        ask(&asked)?;
    }

    filled.put(&tasks(0..256))?;
    at_next(folder.path(), Place::Before(Call::Ask), Happens::Fails);
    assert!(matches!(nearest(&asked, everything, &[]), Err(VectorIndexError::NotReady(_))));
    filled.prepare()?;
    assert!(says_the_staged_fault(nearest(&asked, everything, &[])));
    Ok(())
}

/// What was built stands in the store before it is written to the disk, and the writing takes long.
#[test]
fn an_ask_is_answered_beside_a_building() -> Checked {
    let folder = MadeUpFolder::new()?;
    let Opened { mut filled, asked } = opened_in(folder.path())?;
    filled.put(&tasks(0..300))?;
    filled.prepare()?;
    // Enough that it is due to be built again, and no more than may wait while it is asked.
    filled.put(&tasks(300..556))?;
    std::thread::scope(|threads| {
        let hold = hold_at_next(folder.path(), Place::Built);
        let building = threads.spawn(|| filled.prepare());
        assert!(hold.is_reached_within(LONG_ENOUGH));
        let (asks, (tells, told)) = (&asked, mpsc::channel());
        threads.spawn(move || tells.send(nearest(asks, bounds(None, EVERY_KIND), &[])).ok());
        let found = told.recv_timeout(LONG_ENOUGH).expect("an answer while the building waits")?;
        assert_eq!((found.candidates.len(), found.in_reach), (50, 556));
        drop(hold);
        building.join().expect("a building does not panic")
    })?;
    assert_eq!(asked.state()?.not_ready, None);
    Ok(())
}
