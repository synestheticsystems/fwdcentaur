//! The embedding model Qwen3-Embedding-0.6B, as an
//! [`Embedder`](fwd_core::search_contract::modules::embedder::Embedder): it turns a record's text, or a
//! query, into 1,024 numbers, on this Mac's graphics processor.
//!
//! The model is three files in a folder that the caller names. They are the files of one published
//! revision, whose hashes stand here, and each is checked as it is read (`model_files.rs`). A folder that
//! lacks one, or holds another in its place, loads nothing, and the error says which it was.
//!
//! **Nothing here fetches anything.** The library that runs the model can be had for the graphics
//! processor only with a download client compiled in. No call of this crate reaches that client, whether
//! the files are missing, cannot be read or fail their check, and `tests/nothing_is_fetched.rs` holds it to
//! that.
//!
//! The crate knows the model and the contract, and nothing of who asks it, in which process it runs or
//! where the vectors go. All of it is behind the feature `model`, without which it is empty.
#![cfg(feature = "model")]

mod embedder;
#[cfg(test)]
#[path = "../tests/fetching/mod.rs"]
mod fetching;
mod load_error;
mod model_files;

pub use embedder::{fingerprint, Qwen3Embedder};
pub use load_error::LoadError;
