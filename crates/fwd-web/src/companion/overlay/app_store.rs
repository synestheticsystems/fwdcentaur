//! The app's store as the panel over a companion view reads it, which the companion view does without:
//! opened for the first thing that is drawn from it, with its clock (`clock::keep_time`). The store lives
//! as long as the page, and the clock ends with the owner it is started under: so it is started under the
//! companion view's, and not under that of the level that opened the store, with which it would stop, and
//! no task would come due on the page again.

use crate::{clock, store};
use leptos::prelude::*;

/// The app's store, for the parts of one companion view's panel.
#[derive(Clone, Copy)]
pub struct AppStore {
    /// The companion view's owner.
    view: StoredValue<WeakOwner>,
    clock_started: StoredValue<bool>,
}

impl AppStore {
    /// Called in the companion view, whose owner the clock is kept under.
    pub fn new() -> AppStore {
        let view = Owner::current().expect("a component has an owner").downgrade();
        AppStore { view: StoredValue::new(view), clock_started: StoredValue::new(false) }
    }

    /// Opens the store, or says why it was refused.
    pub fn open(self) -> Result<(), String> {
        store::open()?;
        self.start_clock(clock::keep_time);
        Ok(())
    }

    /// Has `start` start the clock, the first time it is asked.
    fn start_clock(self, start: impl FnOnce()) {
        if self.clock_started.get_value() {
            return;
        }
        if let Some(view) = self.view.with_value(WeakOwner::upgrade) {
            self.clock_started.set_value(true);
            view.with(start);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    /// A first level opens the store, which starts the clock; the level goes, and another opens the store
    /// again; then the companion view goes, as it does when the page shows another session's.
    #[test]
    fn the_clock_starts_once_and_ends_with_the_companion_view_and_not_with_a_level() {
        let (started, ended) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let count = |of: &Arc<AtomicUsize>| of.load(Ordering::Relaxed);
        let start = || {
            let (started, ended) = (started.clone(), ended.clone());
            move || {
                started.fetch_add(1, Ordering::Relaxed);
                on_cleanup(move || {
                    ended.fetch_add(1, Ordering::Relaxed);
                });
            }
        };
        let view = Owner::new();
        let app_store = view.with(AppStore::new);
        for _ in 0..2 {
            let level = view.with(Owner::new);
            level.with(|| app_store.start_clock(start()));
            level.cleanup();
            assert_eq!((count(&started), count(&ended)), (1, 0));
        }
        view.cleanup();
        assert_eq!(count(&ended), 1);
    }
}
