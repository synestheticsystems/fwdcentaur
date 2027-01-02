//! What stands after a fault of the database, which a test stages.

use super::*;
use crate::made_up::{
    a_vector, made_by, says_the_staged_fault, says_the_staged_refusal, says_the_staged_want_of_room, LONG_ENOUGH,
    NUMBERS,
};
use crate::staged::{at_next, hold_at_next, Call, Happens, Place};
use crate::OpeningError;
use fwd_core::search_contract::modules::vector_index::NearestVectors;

fn may_wait(filled: &FilledIndex) -> Result<usize, VectorIndexError> {
    Ok(filled.index.read()?.open()?.1.may_wait())
}

/// The ids of what the index says it holds, which have to be those that stand in the database.
fn held(filled: &FilledIndex) -> Result<Vec<String>, Box<dyn Error>> {
    let mut held: Vec<VectorFacts> = filled.held()?;
    let mut in_the_database: Vec<VectorFacts> =
        filled.index.read()?.open()?.0.everything()?.into_iter().map(|stored| stored.facts).collect();
    for list in [&mut held, &mut in_the_database] {
        list.sort_by(|a, b| a.record.cmp(&b.record));
    }
    assert!(held == in_the_database, "the list says what the database holds");
    Ok(held.into_iter().map(|facts| facts.record).collect())
}

#[test]
fn a_put_that_fails_before_the_database_wrote_is_not_held_and_one_that_fails_after_it_is() -> Checked {
    let folder = MadeUpFolder::new()?;
    let Opened { mut filled, .. } = opened_in(folder.path())?;
    filled.put(&tasks(0..1))?;
    at_next(folder.path(), Place::Before(Call::Put), Happens::Fails);
    assert!(says_the_staged_fault(filled.put(&tasks(1..2))));
    assert_eq!(held(&filled)?, ["task-0000"]);
    at_next(folder.path(), Place::Before(Call::Flush), Happens::Fails);
    assert!(says_the_staged_fault(filled.put(&tasks(2..3))));
    assert_eq!(held(&filled)?, ["task-0000", "task-0002"]);
    assert_eq!(may_wait(&filled)?, 3, "each that was tried counts as waiting");
    filled.put(&tasks(1..2))?;
    assert_eq!(held(&filled)?.len(), 3, "and the index goes on");
    Ok(())
}

#[test]
fn of_a_long_list_that_fails_in_the_middle_what_went_in_is_held() -> Checked {
    let folder = MadeUpFolder::new()?;
    let Opened { mut filled, .. } = opened_in(folder.path())?;
    let rows = tasks(0..PUT_AT_ONCE + 500);
    let came_to = std::thread::scope(|threads| {
        let hold = hold_at_next(folder.path(), Place::Before(Call::Put));
        let put = threads.spawn(|| filled.put(&rows));
        assert!(hold.is_reached_within(LONG_ENOUGH));
        // The first part stands at the place already, so this is for the second.
        at_next(folder.path(), Place::Before(Call::Put), Happens::Fails);
        drop(hold);
        put.join().expect("a put does not panic")
    });
    assert!(says_the_staged_fault(came_to));
    assert_eq!(held(&filled)?.len(), PUT_AT_ONCE);
    assert_eq!(may_wait(&filled)?, rows.len(), "all of it is taken to wait, though a part did not go in");
    Ok(())
}

/// An operation of the database can write a part of what it was to write, or all of it, and give an error all the same.
/// The list has then not followed it.
#[test]
fn what_the_database_wrote_before_its_error_is_held_though_the_list_had_not_followed() -> Checked {
    let folder = MadeUpFolder::new()?;
    let Opened { mut filled, .. } = opened_in(folder.path())?;
    filled.put(&tasks(0..2))?;
    let new = tasks(2..3);
    at_next(folder.path(), Place::Before(Call::Flush), Happens::Fails);
    assert!(says_the_staged_fault(filled.index.write(1, |store, held| {
        store.put(&held.as_points(&[&new[0]]))?;
        store.flush()
    })));
    assert_eq!(held(&filled)?, ["task-0000", "task-0001", "task-0002"]);
    at_next(folder.path(), Place::Before(Call::Flush), Happens::Fails);
    assert!(says_the_staged_fault(filled.index.write(0, |store, held| {
        store.take_out(&held.get("task-0000").map(|record| record.number).into_iter().collect::<Vec<_>>())?;
        store.flush()
    })));
    assert_eq!(held(&filled)?, ["task-0001", "task-0002"]);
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
fn a_change_of_facts_and_a_removal_that_fail_are_held_as_the_database_has_them() -> Checked {
    let folder = MadeUpFolder::new()?;
    let Opened { mut filled, .. } = opened_in(folder.path())?;
    filled.put(&tasks(0..2))?;
    let of_the_first = |filled: &FilledIndex| filled.held_for("task-0000");
    for (place, is_changed) in [(Call::ChangeFacts, false), (Call::Flush, true)] {
        at_next(folder.path(), Place::Before(place), Happens::Fails);
        assert!(says_the_staged_fault(filled.change_facts("task-0000", "project-b", SearchedKind::Task)));
        let project = of_the_first(&filled)?.ok_or("it is held")?.project;
        assert_eq!(project == "project-b", is_changed, "{place:?}");
        held(&filled)?;
    }
    for (place, is_held) in [(Call::TakeOut, true), (Call::Flush, false)] {
        at_next(folder.path(), Place::Before(place), Happens::Fails);
        assert!(says_the_staged_fault(filled.take_out(&["task-0000"])));
        assert_eq!(of_the_first(&filled)?.is_some(), is_held, "{place:?}");
        held(&filled)?;
    }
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
    assert_eq!(in_the_database(&filled, "task-0000")?, as_it_should_be("project-b", SearchedKind::Decision));
    // Nothing met it, so the next change does, unless it has nothing to write.
    filled.change_facts("task-0000", "project-b", SearchedKind::Decision)?;
    filled.change_facts("not held", "project-a", SearchedKind::Task)?;
    assert!(says_the_staged_fault(filled.change_facts("task-0000", "project-a", SearchedKind::Task)));
    Ok(())
}

#[test]
fn the_database_is_not_called_for_a_vector_of_another_length_nor_to_take_out_nothing() -> Checked {
    let folder = MadeUpFolder::new()?;
    let Opened { mut filled, .. } = opened_in(folder.path())?;
    let mut rows = tasks(0..2);
    rows[1].vector = a_vector(NUMBERS + 1, 1);
    at_next(folder.path(), Place::Before(Call::Put), Happens::Fails);
    let refused = filled.put(&rows).err().ok_or("it was taken")?;
    let says = refused.to_string();
    assert!(says.contains("task-0001 has 9 numbers") && says.contains(&made_by().to_string()), "{says}");
    assert_eq!(held(&filled)?, [""; 0], "and the record beside it is not held either");
    assert!(says_the_staged_fault(filled.put(&tasks(0..2))), "nothing had met the staged fault until now");

    filled.put(&tasks(0..2))?;
    at_next(folder.path(), Place::Before(Call::TakeOut), Happens::Fails);
    filled.take_out(&[])?;
    filled.take_out(&["not held"])?;
    assert!(says_the_staged_fault(filled.take_out(&["task-0000"])));
    Ok(())
}

/// Everything says that the index is closed, and its folder opens again once both handles are gone and not before.
fn is_let_go_until_it_is_opened_anew(folder: &std::path::Path, opened: Opened) -> Checked {
    let Opened { mut filled, asked } = opened;
    let why = asked.state()?.not_ready.ok_or("it says it may be asked")?;
    assert!(why.contains("has to be opened anew"), "{why}");
    assert!(filled.held().is_err() && filled.held_for("task-0000").is_err());
    for write in [
        filled.put(&tasks(0..1)),
        filled.put(&[]),
        filled.change_facts("task-0000", "project-b", SearchedKind::Task),
        filled.take_out(&["task-0000"]),
        filled.prepare(),
    ] {
        let Err(VectorIndexError::Failed { what, .. }) = write else { return Err("a write went on".into()) };
        assert_eq!(what, format!("the vector index {why}"));
    }
    let is_refused = || matches!(opened_in(folder), Err(OpeningError::OpenElsewhere(_)));
    assert!(is_refused());
    drop(filled);
    assert!(is_refused(), "a handle is left");
    drop(asked);
    let mut again = opened_in(folder)?;
    again.filled.put(&tasks(0..3))?;
    assert_eq!(held(&again.filled)?.len(), 3);
    Ok(())
}

#[test]
fn after_a_panic_in_a_write_or_a_building_the_index_is_closed_until_it_is_opened_anew() -> Checked {
    let places = [Place::Before(Call::Put), Place::Before(Call::Flush), Place::Before(Call::Build), Place::Built];
    for place in places {
        let folder = MadeUpFolder::new()?;
        let mut opened = opened_in(folder.path())?;
        let is_of_the_put = matches!(place, Place::Before(Call::Put | Call::Flush));
        if !is_of_the_put {
            opened.filled.put(&tasks(0..256))?;
        }
        at_next(folder.path(), place, Happens::Panics);
        let came_to = if is_of_the_put { opened.filled.put(&tasks(0..1)) } else { opened.filled.prepare() };
        assert!(says_the_staged_fault(came_to), "{place:?}");
        is_let_go_until_it_is_opened_anew(folder.path(), opened)?;
    }
    Ok(())
}

#[test]
fn an_error_after_which_the_database_cannot_be_read_closes_the_index_too() -> Checked {
    let folder = MadeUpFolder::new()?;
    let mut opened = opened_in(folder.path())?;
    at_next(folder.path(), Place::Before(Call::Put), Happens::Fails);
    at_next(folder.path(), Place::Before(Call::Read), Happens::Fails);
    assert!(says_the_staged_fault(opened.filled.put(&tasks(0..1))));
    is_let_go_until_it_is_opened_anew(folder.path(), opened)
}

#[test]
fn a_building_that_fails_leaves_what_is_held_and_the_next_one_makes_it_ready() -> Checked {
    for place in [Place::Before(Call::Build), Place::Built, Place::Before(Call::Flush)] {
        let folder = MadeUpFolder::new()?;
        let mut opened = opened_in(folder.path())?;
        opened.filled.put(&tasks(0..300))?;
        at_next(folder.path(), place, Happens::Fails);
        assert!(says_the_staged_fault(opened.filled.prepare()), "{place:?}");
        assert_eq!(held(&opened.filled)?.len(), 300);
        assert_eq!(opened.asked.state()?.not_ready.as_deref(), Some("is being made"), "{place:?}");
        opened.filled.prepare()?;
        assert_eq!(opened.asked.state()?.not_ready, None, "{place:?}");
    }
    Ok(())
}

#[test]
fn a_write_and_a_building_that_find_no_room_or_are_refused_by_the_system_say_which_and_the_index_goes_on() -> Checked {
    type Write = fn(&mut FilledIndex) -> Result<(), VectorIndexError>;
    let writes: [(Place, Write); 8] = [
        (Place::Before(Call::Put), |filled| filled.put(&tasks(300..301))),
        (Place::Before(Call::Flush), |filled| filled.put(&tasks(300..301))),
        (Place::Before(Call::ChangeFacts), |filled| filled.change_facts("task-0000", "project-b", SearchedKind::Task)),
        (Place::Before(Call::TakeOut), |filled| filled.take_out(&["task-0001"])),
        (Place::Before(Call::Build), |filled| filled.prepare()),
        (Place::Built, |filled| filled.prepare()),
        (Place::Before(Call::Flush), |filled| filled.prepare()),
        // What stands in the graph is read after it was built.
        (Place::Before(Call::Read), |filled| filled.prepare()),
    ];
    let folder = MadeUpFolder::new()?;
    let Opened { mut filled, asked } = opened_in(folder.path())?;
    filled.put(&tasks(0..300))?;
    for (at, (place, write)) in writes.into_iter().enumerate() {
        at_next(folder.path(), place, Happens::FindsNoRoom);
        assert!(says_the_staged_want_of_room(write(&mut filled)), "write {at}, {place:?}");
        held(&filled)?;
        at_next(folder.path(), place, Happens::HasNoRight);
        assert!(says_the_staged_refusal(write(&mut filled)), "write {at}, {place:?}");
        held(&filled)?;
    }
    filled.prepare()?;
    assert_eq!(asked.state()?.not_ready, None);
    Ok(())
}
