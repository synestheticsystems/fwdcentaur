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
//! A query brings records forward as candidates, by the words they hold, and a record it names
//! by its address, a decision's number or the start of an id, is looked up.
//!
//! Likeness brings records forward too. An embedding model turns the opening of a record's text into
//! a vector, and a vector index says which vectors are nearest to a query's. Each is a module of
//! another crate, which this one knows by the contract it keeps (`fwd_core::search_contract`), and each is
//! held by one process. So whatever needs a vector is done there (`likeness::nearest_records`), and a search, which may
//! run in any, asks for it once and gets ids. One piece of logic keeps the two indexes level with the store
//! (`keeping::filling`).
//!
//! Making the vectors is dear, and what finds the nearest among them can be lost. So the crate has a plain table
//! that keeps every vector (`likeness::vector_table`) and says which records have one. What finds the nearest
//! stands behind that table, and is filled from it again when it fails.
//!
//! A search starts from its searcher's session, in what it brings forward and in what order (`search`),
//! and its answer is lines an agent reads, each of which says why it is there (`search::lines`). The tasks
//! nearest to a sentence can also say which scope it may belong to (`likeness::scope_vote`).
//!
//! fwd's index is this machine's list of projects (`fwd_core::project::Index`), so the one here is the
//! search index and the other the vector index, in full, wherever one of them is named. The table that keeps the
//! vectors is the table of vectors.
//!
//! The crate takes from `fwd-core` those contracts and the rules by which fwd reads a decision's number and
//! the start of an id. Where a rule there takes a typed value that is only a text here, the crate has the
//! rule for the text, and a test holds the two level. It names no model, no vector database and no harness.
//! It is plain synchronous code, which whoever keeps the indexes current runs on a thread of its own, while a
//! command that searches opens the search index to read only, and the vector index not at all. An id is fwd's
//! base64 text, which the crate compares and never decodes.

pub mod keeping;
pub mod likeness;
#[cfg(test)]
mod made_up_modules;
pub mod search;
mod word;

pub use fwd_core::search_contract::bounds::{SearchReach, SearchedKind};
pub use keeping::derived_file::A_SEARCH_WAITS_AT_A_LOCK;
pub use keeping::search_index::{Keeper, SearchIndex, SearchIndexError};
