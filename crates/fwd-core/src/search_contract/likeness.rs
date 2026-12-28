//! What passes between a search and whoever keeps the two modules, when a search asks for the records that
//! are like its query.
//!
//! A search runs in the process of whoever asks it, and an embedding model and a vector index are each
//! held by one process, the daemon. So a search makes one ask ([`LikenessAsk`]), and gets one reply: the
//! nearest records ([`NearestRecords`]), or one word that says why there are none ([`LikenessOff`]). There is
//! no half answer. In JSON a reply is a `Result` of the two, as serde writes it. Within the daemon the same
//! types pass without JSON.
//!
//! Nothing of a record passes but its id. Beside the ids there are the query's own words, the bounds of the
//! search, counts, and words of fixed lists. An id is a `String` here, and every one is checked to be an id
//! as it is written and as it is read (`ids.rs`), so that no title gets across in the place of one. A field
//! that is not known is refused.

pub mod ask;
mod ids;
pub mod off;
pub mod reply;

pub use ask::LikenessAsk;
pub use off::LikenessOff;
pub use reply::{LeaningRecord, NearestRecords};

#[cfg(test)]
mod tests;
