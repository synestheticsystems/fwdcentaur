use super::*;
use crate::made_up::{opened_in, tasks, MadeUpFolder};
use fwd_core::search_contract::modules::vector_index::FillVectorIndex;
use std::error::Error;

#[cfg(debug_assertions)]
mod another_process;
mod emptied_without_an_opening;
#[cfg(debug_assertions)]
mod killed;
mod on_a_small_volume;
#[cfg(unix)]
mod refused_by_the_system;
mod what_an_error_leaves;

/// One thread fills an index while any number ask it.
#[test]
fn the_handle_that_fills_goes_to_a_thread_and_the_one_that_asks_is_shared_by_many() {
    fn goes_to_a_thread<T: Send>() {}
    fn is_shared<T: Send + Sync>() {}
    goes_to_a_thread::<FilledIndex>();
    is_shared::<AskedIndex>();
}

#[test]
fn a_folder_opens_again_when_both_handles_are_gone_and_not_before() -> Result<(), Box<dyn Error>> {
    let place = MadeUpFolder::new()?;
    let folder = place.path();
    for is_filled_dropped_first in [true, false] {
        let Opened { mut filled, asked } = opened_in(folder)?;
        filled.put(&tasks(0..3))?;
        let is_refused = || matches!(opened_in(folder), Err(OpeningError::OpenElsewhere(path)) if path == folder);
        assert!(is_refused());
        assert_eq!(filled.held()?.len(), 3, "a refused opening empties nothing");
        if is_filled_dropped_first {
            drop(filled);
            assert!(is_refused(), "the handle that asks is left");
            drop(asked);
        } else {
            drop(asked);
            assert!(is_refused(), "the handle that fills is left");
            drop(filled);
        }
    }
    let opened = opened_in(folder)?;
    assert_eq!(opened.filled.held()?, [], "and what it held before is gone");
    Ok(())
}

/// Whatever an earlier run or another build left there, by the mark alone.
#[test]
fn a_folder_with_the_mark_opens_empty_though_the_mark_does_not_read_or_is_a_newer_builds() -> Result<(), Box<dyn Error>>
{
    for mark in [&b"A vec"[..], &[0xff, 0xfe, 0x00], b"layout 2\nsomething new\n"] {
        let folder = MadeUpFolder::new()?;
        opened_in(folder.path())?.filled.put(&tasks(0..3))?;
        std::fs::write(folder.path().join("fwd-search-edge.mark"), mark)?;
        std::fs::write(folder.path().join("something-new"), "of a newer build")?;
        let mut opened = opened_in(folder.path())?;
        assert_eq!(opened.filled.held()?, []);
        opened.filled.put(&tasks(0..1))?;
        assert!(!folder.path().join("something-new").exists());
    }
    Ok(())
}

/// Whoever opened a folder whose store is still being closed would work on its files beside it.
#[cfg(debug_assertions)]
#[test]
fn a_folder_opens_again_only_when_its_store_is_closed() -> Result<(), Box<dyn Error>> {
    use crate::database::staged::{hold_at_next, Call, Place};
    use crate::made_up::LONG_ENOUGH;
    let folder = MadeUpFolder::new()?;
    let opened = opened_in(folder.path())?;
    std::thread::scope(|threads| {
        let hold = hold_at_next(folder.path(), Place::Before(Call::Close));
        let closing = threads.spawn(|| drop(opened));
        assert!(hold.is_reached_within(LONG_ENOUGH));
        assert!(matches!(opened_in(folder.path()), Err(OpeningError::OpenElsewhere(_))));
        drop(hold);
        assert!(closing.join().is_ok());
    });
    opened_in(folder.path())?;
    Ok(())
}
