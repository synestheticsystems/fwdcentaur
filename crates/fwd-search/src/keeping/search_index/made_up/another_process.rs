//! Another process at work on a test's search index: a second connection that acts at the one moment
//! its test is about, so that what two do at once is the same in every run.

use crate::keeping::search_index::SearchIndex;
use rusqlite::Connection;
use std::cell::RefCell;

/// A connection of its own to the file of `index`, as another process has one.
pub(crate) fn another_connection(index: &SearchIndex) -> rusqlite::Result<Connection> {
    Connection::open(&index.path)
}

/// What another process does while a test's search index is at work.
type Act = Box<dyn FnOnce() -> rusqlite::Result<()>>;

/// The moment an [`Act`] is staged for, and what came of it.
enum Staged {
    /// Before the first statement that holds these words, or, with none, at a lock.
    For(Option<&'static str>, Act),
    Done(rusqlite::Result<()>),
}

thread_local! {
    /// SQLite calls back a plain function, which finds here what its test staged.
    static STAGED: RefCell<Option<Staged>> = const { RefCell::new(None) };
}

/// Does what is staged if its moment is `now`, and says whether it did.
fn act_if_staged_for(now: impl FnOnce(Option<&'static str>) -> bool) -> bool {
    STAGED.with(|staged| {
        let act = match staged.take() {
            Some(Staged::For(moment, act)) if now(moment) => act,
            other => {
                staged.replace(other);
                return false;
            }
        };
        let done = act();
        staged.replace(Some(Staged::Done(done)));
        true
    })
}

/// Has another process `act` once, just before `index` runs its next statement that holds
/// `statement`.
pub(crate) fn just_before(
    statement: &'static str,
    index: &mut SearchIndex,
    act: impl FnOnce() -> rusqlite::Result<()> + 'static,
) {
    STAGED.set(Some(Staged::For(Some(statement), Box::new(act))));
    index.conn.trace(Some(|sql| {
        act_if_staged_for(|moment| moment.is_some_and(|statement| sql.contains(statement)));
    }));
}

/// Has another process `act` once, when `index` meets a lock and waits. Waiting a second time
/// ends in SQLite's error.
pub(crate) fn as_it_waits_at_a_lock(
    index: &SearchIndex,
    act: impl FnOnce() -> rusqlite::Result<()> + 'static,
) -> rusqlite::Result<()> {
    STAGED.set(Some(Staged::For(None, Box::new(act))));
    index.conn.busy_handler(Some(|_| act_if_staged_for(|moment| moment.is_none())))
}

/// What came of the act that was staged, whose moment must have come.
pub(crate) fn it_happened() -> rusqlite::Result<()> {
    match STAGED.take() {
        Some(Staged::Done(done)) => done,
        _ => panic!("the moment another process was to act at never came"),
    }
}
