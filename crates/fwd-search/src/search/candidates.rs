//! Candidates: the records a query brings forward, before anything sets their order for
//! whoever asked it.
//!
//! A query is what is searched for, in one string; a question is a kind of record. A query's words
//! bring forward the records that hold them (`words.rs`), and a word that is a record's address, a
//! decision's number or the start of an id that it has or had, is looked up (`lookup.rs`). The query as a
//! whole brings forward the records whose texts are like it (`likeness.rs`). What the two brought forward is then one
//! list (`joining.rs`).

pub mod joining;
pub(crate) mod likeness;
mod lookup;
mod query;
mod words;

pub use lookup::{LookedUp, NamedBy};
pub(crate) use query::holds_a_word;
pub use query::starts_of_ids;
pub use words::FoundByWords;
