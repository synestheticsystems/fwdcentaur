//! A vector index for fwd's search, kept by the vector database Qdrant Edge, a library inside the process.
//!
//! It keeps the contract of a vector index (`fwd_core::search_contract::vector_index`) and knows nothing of who fills
//! it, of the table its vectors come from or of the model that made them. No type, error or function that it shows
//! names the database, so that an index over another can take its place.
//!
//! All of it is behind the feature `edge`, without which the crate is empty.
#![cfg(feature = "edge")]
// A fault here ends a search or a write with an error, and never the thread that asked.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used, clippy::panic))]
// What stands here is used by the handles that fill the index and ask it, which are still to come.
#![allow(dead_code)]

mod facts;
mod folder;
mod settings;
#[cfg(debug_assertions)]
pub mod staged;
mod store;

pub use folder::OpeningError;
