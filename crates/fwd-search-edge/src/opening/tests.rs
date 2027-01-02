use super::*;
use crate::made_up::{opened_in, tasks, MadeUpFolder};
use fwd_core::search_contract::modules::vector_index::FillVectorIndex;
use std::error::Error;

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

/// Whoever opened a folder whose store is still being closed would work on its files beside it.
#[cfg(debug_assertions)]
#[test]
fn a_folder_opens_again_only_when_its_store_is_closed() -> Result<(), Box<dyn Error>> {
    use crate::staged::{hold_at_next, Call, Place};
    let folder = MadeUpFolder::new()?;
    let opened = opened_in(folder.path())?;
    std::thread::scope(|threads| {
        let hold = hold_at_next(folder.path(), Place::Before(Call::Close));
        let closing = threads.spawn(|| drop(opened));
        assert!(hold.is_reached_within(std::time::Duration::from_secs(60)));
        assert!(matches!(opened_in(folder.path()), Err(OpeningError::OpenElsewhere(_))));
        drop(hold);
        assert!(closing.join().is_ok());
    });
    opened_in(folder.path())?;
    Ok(())
}
