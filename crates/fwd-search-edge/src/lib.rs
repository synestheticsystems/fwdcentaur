//! A vector index for fwd's search, kept by the vector database Qdrant Edge, a library inside the process.
//!
//! It keeps the contract of a vector index (`fwd_core::search_contract::modules::vector_index`) and knows nothing of
//! who fills it, of the table its vectors come from or of the model that made them. No type, error or function that it
//! shows names the database, so that an index over another can take its place.
//!
//! The database links near vectors in a graph, and a search walks the links. What is put waits outside the graph until
//! the next building, and every search compares with all that waits. Whether a search may be answered yet, whether it
//! compares with a whole set or walks (`vector_index/question.rs`), and when the database is asked to build, is decided
//! here by counts of this module's own (`vector_index/held.rs`), since the database says neither how many wait nor,
//! exactly, how many vectors most sets hold.
//!
//! What speaks to the database stands in `database`, the index with the half that fills it and the half that asks it in
//! `vector_index`, and how one opens, with the folder that it is kept in, in `opening`.
//!
//! All of it is behind the feature `edge`, without which the crate is empty.
#![cfg(feature = "edge")]
// A fault here ends a search or a write with an error, and never the thread that asked.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

mod database;
#[cfg(test)]
mod made_up;
mod opening;
mod vector_index;

#[cfg(debug_assertions)]
pub use database::staged;
pub use opening::{empty_folder, open_anew, Opened, OpeningError, WhoseDoing};
pub use vector_index::{AskedIndex, FilledIndex};
