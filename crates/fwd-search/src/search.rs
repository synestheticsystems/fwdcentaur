//! A search: what a query brings forward (`candidates`). Whoever wants to find by words takes
//! [`SearchIndex::candidates_by_words`](crate::SearchIndex::candidates_by_words).
//!
//! No state of a record moves it. A rejected task and a decision that was repealed stand where their
//! text puts them, and what replaced a decision is a relation and no state.

pub mod candidates;
