//! What stands between a search and the modules it is answered with: the contract that an embedding
//! model and a vector index each keep, and what passes between a search and whoever keeps the two.
//!
//! An embedding model turns a text into a list of numbers, a vector, so that texts that mean alike
//! have vectors that are near each other (`modules/embedder.rs`). A vector index holds one for each record
//! and says which records are nearest to a vector (`modules/vector_index.rs`). Each of the two is a module
//! that can be taken out and replaced, so what is specific to a model or to a database is in its
//! module, and here is only what every such module is held to, with what the two halves of a search
//! must agree on: the text a model is given of a record (`modules/embedded_text.rs`), what a vector is
//! (`modules/vector.rs`) and what a search may bring forward (`bounds.rs`). What a vector index is held to is asked of
//! each by one suite of tests, which its crate runs (`modules/vector_index/suite.rs`).
//!
//! A search does not hold the two modules. It asks whoever does, once, for the records that are like its
//! query, and the ask and the reply are types of their own (`likeness.rs`). The words that it searches by itself
//! are kept by the daemon, which says how they stand (`health/words_state.rs`), and how the whole of search does
//! (`health/search_health.rs`).
//!
//! Nothing here uses another part of `fwd-core` but the calendar, by which an instant is written, and nothing
//! outside this folder adds to what is here.
//!
//! It stands in `fwd-core`, and not in the crate that searches (`crates/fwd-search`), so that a module
//! depends on what it is held to and on nothing of the search that asks it. It is behind the `native`
//! feature, which brings the hash that a text is known by, so the web page is built without it.

pub mod bounds;
pub mod health;
pub mod likeness;
pub mod modules;
