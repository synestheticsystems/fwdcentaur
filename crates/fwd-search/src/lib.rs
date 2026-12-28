//! Search over fwd's records, by which one is found when no one has its id: by its words, by its likeness to
//! what was asked, and from where its searcher works.
//!
//! The search index, a file beside the store, says which records hold which words and what each record is
//! tied to: its scope, the task a comment is on, a decision it cites. It is derived data, as the anchors'
//! store is (`fwd_core::sidecar`): one machine works it out from the store, it is never synced, and
//! nothing in it is needed for correctness, so a file laid out by an older build is emptied and
//! filled again. It holds the words of a record's text, each by its stem and its place, and not the
//! text as it was written. What a search prints of a record is read from the store at that moment,
//! so an answer never shows words a record no longer has.
//!
//! Likeness brings records forward. An embedding model turns the opening of a record's text into
//! a vector, and a vector index says which vectors are nearest to a query's. Each is a module of
//! another crate, which this one knows by the contract it keeps (`fwd_core::search_contract`). One piece
//! of logic keeps the two indexes level with the store (`filling`).
//!
//! The tasks nearest to a sentence can say which scope it may belong to (`scope_vote`).
//!
//! fwd's index is this machine's list of projects (`fwd_core::project::Index`), so the one here is the
//! search index and the other the vector index, in full, wherever one of them is named.
//!
//! The crate takes those contracts alone from `fwd-core`, and names no model, no vector database and no
//! harness. It is plain synchronous code, which whoever keeps the indexes current runs on a thread of its
//! own, while a command that searches opens them to read only. An id is fwd's base64 text, which the crate
//! compares and never decodes.

pub mod embedding;
pub mod filling;
#[cfg(test)]
mod made_up_modules;
pub mod scope_vote;
pub mod search_index;
mod word;

pub use fwd_core::search_contract::bounds::{SearchReach, SearchedKind};
pub use search_index::{SearchIndex, SearchIndexError};
