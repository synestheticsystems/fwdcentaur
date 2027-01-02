//! What a fault of the database does to a write and to a building, which a test stages.

use super::*;
use crate::database::staged::{at_next, hold_at_next, Call, Happens, Place};
use crate::made_up::{
    a_vector, made_by, says_the_staged_fault, says_the_staged_refusal, says_the_staged_want_of_room, LONG_ENOUGH,
    NUMBERS,
};
use crate::vector_index::CLOSED;
use crate::OpeningError;
use fwd_core::search_contract::modules::vector_index::NearestVectors;
use std::sync::atomic::{AtomicUsize, Ordering};
use tracing::dispatcher::{self, Dispatch};

/// That every call says that the index is closed.
fn is_closed(Opened { filled, asked }: &mut Opened) -> Checked {
    assert_eq!(asked.state()?.not_ready.as_deref(), Some(CLOSED));
    assert!(filled.held().is_err() && filled.held_for("task-0000").is_err());
    for write in [
        filled.put(&tasks(0..1)),
        filled.put(&[]),
        filled.change_facts("task-0000", "project-b", SearchedKind::Task),
        filled.take_out(&["task-0000"]),
        filled.prepare(),
    ] {
        let Err(VectorIndexError::Failed { what, cause: None }) = write else {
            return Err(format!("a write came to {write:?}").into());
        };
        assert_eq!(what, format!("the vector index {CLOSED}"));
    }
    Ok(())
}

type Write = fn(&mut FilledIndex) -> Result<(), VectorIndexError>;

/// Every place where a write or a building calls the database, or has just called it, with a call that comes by there
/// where so many tasks are held.
const EVERY_PLACE: [(Place, usize, Write); 11] = [
    (Place::Before(Call::Put), 2, |filled| filled.put(&tasks(2..3))),
    (Place::Before(Call::Flush), 2, |filled| filled.put(&tasks(2..3))),
    (Place::Before(Call::ChangeFacts), 2, |filled| filled.change_facts("task-0000", "project-b", SearchedKind::Task)),
    (Place::Before(Call::Flush), 2, |filled| filled.change_facts("task-0000", "project-b", SearchedKind::Task)),
    (Place::Before(Call::TakeOut), 2, |filled| filled.take_out(&["task-0001"])),
    (Place::Before(Call::Flush), 2, |filled| filled.take_out(&["task-0001"])),
    (Place::Before(Call::TakeOut), 2, |filled| {
        filled.put(&[without_a_vector("task-0001", "project-a", SearchedKind::Task)])
    }),
    (Place::Before(Call::Build), 256, |filled| filled.prepare()),
    (Place::Built, 256, |filled| filled.prepare()),
    (Place::Before(Call::Flush), 256, |filled| filled.prepare()),
    // How many stand in the graph is read after it was built.
    (Place::Before(Call::Read), 256, |filled| filled.prepare()),
];

#[test]
fn the_first_fault_of_a_write_or_a_building_is_told_by_its_kind_and_closes_the_index() -> Checked {
    type Says = fn(Result<(), VectorIndexError>) -> bool;
    let kinds: [(Happens, Says); 4] = [
        (Happens::Fails, says_the_staged_fault),
        (Happens::FindsNoRoom, says_the_staged_want_of_room),
        (Happens::HasNoRight, says_the_staged_refusal),
        (Happens::Panics, says_the_staged_fault),
    ];
    for (place, held, write) in EVERY_PLACE {
        for (happens, is_told) in kinds {
            let folder = MadeUpFolder::new()?;
            let mut opened = opened_in(folder.path())?;
            opened.filled.put(&tasks(0..held))?;
            at_next(folder.path(), place, happens);
            assert!(is_told(write(&mut opened.filled)), "{happens:?} at {place:?}");
            is_closed(&mut opened).map_err(|error| format!("{happens:?} at {place:?}: {error}"))?;
        }
    }
    Ok(())
}

/// The first part of it stands in the database by then.
#[test]
fn a_long_list_whose_second_part_fails_closes_the_index() -> Checked {
    let folder = MadeUpFolder::new()?;
    let mut opened = opened_in(folder.path())?;
    let came_to = std::thread::scope(|threads| {
        let hold = hold_at_next(folder.path(), Place::Before(Call::Put));
        let put = threads.spawn(|| opened.filled.put(&tasks(0..PUT_AT_ONCE + 1)));
        assert!(hold.is_reached_within(LONG_ENOUGH));
        // The first part stands at the place already, so the second meets this.
        at_next(folder.path(), Place::Before(Call::Put), Happens::Fails);
        drop(hold);
        put.join().expect("a put does not panic")
    });
    assert!(says_the_staged_fault(came_to));
    is_closed(&mut opened)
}

#[test]
fn a_closed_index_is_opened_anew_once_both_handles_are_gone_and_not_before() -> Checked {
    let folder = MadeUpFolder::new()?;
    let Opened { mut filled, asked } = opened_in(folder.path())?;
    at_next(folder.path(), Place::Before(Call::Put), Happens::Fails);
    assert!(says_the_staged_fault(filled.put(&tasks(0..1))));
    let is_refused = || matches!(opened_in(folder.path()), Err(OpeningError::OpenElsewhere(_)));
    assert!(is_refused());
    drop(filled);
    assert!(is_refused(), "a handle is left");
    drop(asked);
    let mut again = opened_in(folder.path())?;
    again.filled.put(&tasks(0..3))?;
    assert_eq!(again.filled.held()?.len(), 3);
    Ok(())
}

/// A building of many vectors takes long, and searches go on beside it.
#[test]
fn the_index_answers_while_it_is_built() -> Checked {
    let folder = MadeUpFolder::new()?;
    let Opened { mut filled, asked } = opened_in(folder.path())?;
    filled.put(&tasks(0..256))?;
    std::thread::scope(|threads| {
        let hold = hold_at_next(folder.path(), Place::Before(Call::Build));
        let building = threads.spawn(|| filled.prepare());
        assert!(hold.is_reached_within(LONG_ENOUGH));
        let (asks, (tells, told)) = (&asked, std::sync::mpsc::channel());
        threads.spawn(move || tells.send(asks.state()).ok());
        let state = told.recv_timeout(LONG_ENOUGH).expect("an answer while the building waits");
        assert_eq!(state?.not_ready.as_deref(), Some("is being made"));
        drop(hold);
        building.join().expect("a building does not panic")
    })?;
    assert_eq!(asked.state()?.not_ready, None);
    Ok(())
}

#[test]
fn a_change_of_facts_is_one_operation() -> Checked {
    let folder = MadeUpFolder::new()?;
    let Opened { mut filled, .. } = opened_in(folder.path())?;
    filled.put(&tasks(0..1))?;
    let came_to = std::thread::scope(|threads| {
        let hold = hold_at_next(folder.path(), Place::Before(Call::ChangeFacts));
        let change = threads.spawn(|| filled.change_facts("task-0000", "project-b", SearchedKind::Decision));
        assert!(hold.is_reached_within(LONG_ENOUGH));
        // The change stands at the place already, so a second operation of it would meet this.
        at_next(folder.path(), Place::Before(Call::ChangeFacts), Happens::Fails);
        drop(hold);
        change.join().expect("a change of facts does not panic")
    });
    came_to?;
    assert_eq!(found_by(&filled, "task-0000")?, as_it_should_be("project-b", SearchedKind::Decision));
    // Nothing met it, so the next change does, unless it has nothing to write.
    filled.change_facts("task-0000", "project-b", SearchedKind::Decision)?;
    filled.change_facts("not held", "project-a", SearchedKind::Task)?;
    assert!(says_the_staged_fault(filled.change_facts("task-0000", "project-a", SearchedKind::Task)));
    Ok(())
}

#[test]
fn the_database_is_not_called_for_a_vector_of_another_length_nor_to_take_out_nothing() -> Checked {
    let folder = MadeUpFolder::new()?;
    let Opened { mut filled, asked } = opened_in(folder.path())?;
    filled.put(&tasks(2..3))?;
    let mut rows = tasks(0..2);
    rows[1].vector = a_vector(NUMBERS + 1, 1);
    at_next(folder.path(), Place::Before(Call::Put), Happens::Fails);
    let refused = filled.put(&rows).err().ok_or("it was taken")?;
    let says = refused.to_string();
    assert!(says.contains("task-0001 has 9 numbers") && says.contains(&made_by().to_string()), "{says}");
    assert_eq!(filled.held_for("task-0000")?, None, "and the record beside it is not held either");
    assert_eq!(asked.state()?.not_ready, None, "a refusal closes nothing");
    assert!(says_the_staged_fault(filled.put(&tasks(0..2))), "nothing had met the staged fault until now");
    drop((filled, asked));

    let Opened { mut filled, .. } = opened_in(folder.path())?;
    filled.put(&tasks(0..2))?;
    at_next(folder.path(), Place::Before(Call::TakeOut), Happens::Fails);
    filled.take_out(&[])?;
    filled.take_out(&["not held"])?;
    assert!(says_the_staged_fault(filled.take_out(&["task-0000"])));
    Ok(())
}

/// To ask for its vector would not tell, since the database gives none either where it holds a record without one.
#[test]
fn the_database_is_not_called_for_a_record_without_a_vector() -> Checked {
    let folder = MadeUpFolder::new()?;
    let Opened { mut filled, .. } = opened_in(folder.path())?;
    for call in [Call::Put, Call::ChangeFacts, Call::TakeOut, Call::Flush] {
        at_next(folder.path(), Place::Before(call), Happens::Fails);
    }
    filled.put(&[without_a_vector("blank", "project-a", SearchedKind::Task)])?;
    filled.change_facts("blank", "project-b", SearchedKind::Task)?;
    filled.take_out(&["blank"])?;
    assert_eq!(filled.held()?, []);
    assert!(says_the_staged_fault(filled.put(&tasks(0..1))), "nothing had met a staged fault until now");
    Ok(())
}

/// Counts what this crate logs on the threads that it is the default of.
#[derive(Clone, Default)]
struct CountsLogs(Arc<AtomicUsize>);

impl tracing::Subscriber for CountsLogs {
    fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
        metadata.target().starts_with(env!("CARGO_CRATE_NAME"))
    }

    fn event(&self, _: &tracing::Event<'_>) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }

    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

#[test]
fn a_panic_is_logged_once_whichever_call_meets_it() -> Checked {
    type Meets = fn(&mut Opened) -> Result<(), VectorIndexError>;
    let calls: [(Call, Meets); 3] = [
        (Call::Put, |opened| opened.filled.put(&tasks(300..301))),
        (Call::Build, |opened| opened.filled.prepare()),
        (Call::Read, |opened| opened.asked.vector_of("task-0000", &made_by()).map(drop)),
    ];
    let logged = CountsLogs::default();
    // While there is but one, a thread of another test that logs something first has it taken for what nobody listens
    // to.
    let (log, _another) = (Dispatch::new(logged.clone()), Dispatch::new(CountsLogs::default()));
    for (call, meets) in calls {
        let folder = MadeUpFolder::new()?;
        let mut opened = opened_in(folder.path())?;
        opened.filled.put(&tasks(0..300))?;
        at_next(folder.path(), Place::Before(call), Happens::Panics);
        let came_to = dispatcher::with_default(&log, || meets(&mut opened));
        assert!(says_the_staged_fault(came_to), "{call:?}");
        assert_eq!(logged.0.swap(0, Ordering::SeqCst), 1, "{call:?}");
    }
    Ok(())
}
