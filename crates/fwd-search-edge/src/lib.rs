//! A vector index for fwd's search, kept by the vector database Qdrant Edge, a library inside the process.
//!
//! It keeps the contract of a vector index (`fwd_core::search_contract::modules::vector_index`) and knows nothing of
//! who fills it, of the table its vectors come from or of the model that made them. No type, error or function that it
//! shows names the database, so that an index over another can take its place.
//!
//! The database links near vectors in a graph, and a search walks the links. What is put waits outside the graph until
//! the next building, and every search compares with all that waits. Whether a search may be answered yet, whether it
//! compares with a whole set or walks (`question.rs`), and when the database is asked to build, is decided here by counts
//! of this module's own (`held.rs`), since the database says neither how many wait nor, exactly, how many vectors most
//! sets hold.
//!
//! All of it is behind the feature `edge`, without which the crate is empty.
#![cfg(feature = "edge")]
// A fault here ends a search or a write with an error, and never the thread that asked.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

mod asking;
mod facts;
mod filling;
mod folder;
mod held;
#[cfg(test)]
mod made_up;
mod opening;
mod question;
mod reason;
mod settings;
#[cfg(debug_assertions)]
pub mod staged;
mod store;
mod vector_index;

pub use asking::AskedIndex;
pub use filling::FilledIndex;
pub use opening::{empty_folder, open_anew, Opened, OpeningError, WhoseDoing};
