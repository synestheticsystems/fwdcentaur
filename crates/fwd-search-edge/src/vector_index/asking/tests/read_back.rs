//! Reading vectors back: what is told of one that stands in the database as something else than was put, or not at all.

use super::*;
use crate::database::store::Store;
use crate::made_up::without_a_vector;
use fwd_core::search_contract::modules::vector_index::ReadBack;

/// Writes to the database by the number of a record's vector, behind the index's back.
fn behind_its_back(asked: &AskedIndex, record: &str, write: impl Fn(&Store, u64) -> Result<(), Fault>) -> Checked {
    let written = asked.index.ask(|store, held| match held.number_of(record) {
        Some(number) => Ok(Some(write(store, number).and_then(|()| store.flush())?)),
        None => Ok(None),
    })?;
    Ok(written.ok_or("the record is not held with a vector")?)
}

#[test]
fn a_vector_that_was_changed_or_lost_in_the_database_is_told_from_one_that_is_not_held() -> Checked {
    let folder = MadeUpFolder::new()?;
    let Opened { mut filled, asked } = opened_in(folder.path())?;
    let mut rows = tasks(0..300);
    rows.push(without_a_vector("blank", HERE, Task));
    filled.put(&rows)?;
    filled.prepare()?;
    let RecordVector { facts, vector } = a_row_at(999, "task-0001", HERE, Task);
    let another = vector.ok_or("it has one")?;
    behind_its_back(&asked, "task-0001", |store, number| {
        store.put(&[Point { number, facts: &facts, vector: &another }])
    })?;
    behind_its_back(&asked, "task-0002", |store, number| store.take_out(&[number]))?;

    let read_back = asked.read_back(&["task-0000", "task-0001", "task-0002", "blank", "not held"], &made_by())?;
    let as_put = |vector: &Option<Vector>| vector.as_ref().map(|vector| ReadBack::Numbers(vector.numbers().to_vec()));
    let [whole, changed @ ReadBack::Numbers(_), ReadBack::CannotBeRead(why), blank, not_held] = &read_back[..] else {
        return Err(format!("{read_back:?}").into());
    };
    assert_eq!(Some(whole), as_put(&rows[0].vector).as_ref());
    assert_ne!(Some(changed), as_put(&rows[1].vector).as_ref());
    assert_eq!(why, "its database has none");
    assert_eq!((blank, not_held), (&ReadBack::NotHeld, &ReadBack::NotHeld));
    Ok(())
}

/// What the database says of one vector is no error of the call, and what keeps it from reading any is.
#[cfg(debug_assertions)]
#[test]
fn an_error_of_one_vector_is_said_of_its_record_and_what_the_system_refuses_is_an_error_of_the_call() -> Checked {
    use crate::database::staged::{at_next, Call, Happens, Place, SAID};
    use crate::made_up::{says_the_staged_fault, says_the_staged_refusal, says_the_staged_want_of_room};
    let folder = MadeUpFolder::new()?;
    let Opened { mut filled, asked } = opened_in(folder.path())?;
    filled.put(&tasks(0..2))?;
    let both = || asked.read_back(&["task-0000", "task-0001"], &made_by());
    let next = |happens| at_next(folder.path(), Place::Before(Call::Read), happens);

    next(Happens::Fails);
    let read_back = both()?;
    assert!(matches!(&read_back[0], ReadBack::CannotBeRead(why) if why == SAID), "{read_back:?}");
    assert!(matches!(&read_back[1], ReadBack::Numbers(_)), "{read_back:?}");
    next(Happens::HasNoRight);
    assert!(says_the_staged_refusal(both()));
    next(Happens::FindsNoRoom);
    assert!(says_the_staged_want_of_room(both()));
    assert!(both()?.iter().all(|read| matches!(read, ReadBack::Numbers(_))), "and the index goes on");

    next(Happens::Panics);
    assert!(says_the_staged_fault(both()));
    assert!(matches!(both(), Err(VectorIndexError::NotReady(_))), "as after a panic in any ask");
    Ok(())
}
