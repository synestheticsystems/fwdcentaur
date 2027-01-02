//! The statements that a test's search index runs, for a test of what is asked and how often.

use crate::keeping::search_index::SearchIndex;
use std::cell::RefCell;

thread_local! {
    /// SQLite calls back a plain function, which leaves here what it was called with.
    static RUN: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// What `work` gives, and the statements it had `index` run, in their order, each with its values
/// written out.
pub(crate) fn statements_of<T>(index: &mut SearchIndex, work: impl FnOnce(&SearchIndex) -> T) -> (T, Vec<String>) {
    RUN.take();
    index.conn.trace(Some(|sql| RUN.with_borrow_mut(|run| run.push(sql.to_owned()))));
    let given = work(index);
    index.conn.trace(None);
    (given, RUN.take())
}
