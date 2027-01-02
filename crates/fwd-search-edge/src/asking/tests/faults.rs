//! What an ask comes to that meets a fault of the database, which a test stages, and what the asks beside it come to.

use super::*;
use crate::made_up::{says_the_staged_fault, says_the_staged_refusal, says_the_staged_want_of_room, LONG_ENOUGH};
use crate::staged::{at_next, hold_at_next, Call, Happens, Place};
use std::path::Path;
use std::sync::mpsc;

/// The two calls that ask the database, each with the place where it does.
type Ask = fn(&AskedIndex) -> Result<(), VectorIndexError>;
const BOTH_ASKS: [(Call, Ask); 2] = [
    (Call::Ask, |asked| nearest(asked, bounds(None, EVERY_KIND), &[]).map(drop)),
    (Call::Read, |asked| asked.vector_of("task-0000", &made_by()).map(drop)),
];

fn with_three_tasks(folder: &Path) -> Result<Opened, Box<dyn Error>> {
    let mut opened = opened_in(folder)?;
    opened.filled.put(&tasks(0..3))?;
    Ok(opened)
}

#[test]
fn after_a_panic_in_an_ask_the_index_is_not_ready_until_it_is_opened_anew() -> Checked {
    for (call, ask) in BOTH_ASKS {
        let folder = MadeUpFolder::new()?;
        let Opened { mut filled, asked } = with_three_tasks(folder.path())?;
        at_next(folder.path(), Place::Before(call), Happens::Panics);
        assert!(says_the_staged_fault(ask(&asked)), "{call:?}");
        let why = asked.state()?.not_ready.ok_or("it says it may be asked")?;
        assert!(why.contains("has to be opened anew"), "{why}");
        for (_, ask) in BOTH_ASKS {
            assert!(matches!(ask(&asked), Err(VectorIndexError::NotReady(said)) if said == why), "{call:?}");
        }
        assert!(matches!(filled.put(&tasks(3..4)), Err(VectorIndexError::Failed { .. })), "{call:?}");
        drop((filled, asked));
        let again = with_three_tasks(folder.path())?;
        assert_eq!(nearest(&again.asked, bounds(None, EVERY_KIND), &[])?.in_reach, 3);
    }
    Ok(())
}

#[test]
fn an_ask_that_fails_is_an_error_and_the_next_one_is_answered() -> Checked {
    let folder = MadeUpFolder::new()?;
    let Opened { filled, asked } = with_three_tasks(folder.path())?;
    for (call, ask) in BOTH_ASKS {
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
    for (call, _) in BOTH_ASKS {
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
    for (call, ask) in BOTH_ASKS {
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
