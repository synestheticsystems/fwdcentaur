//! fwd's records as a search needs them: `fwd-search` finds records by their words and by what they are tied to,
//! and knows nothing of how fwd stores one.
//!
//! Whoever fills its search index reads each record and each relation from the store and hands it in (`to_index`).

#[cfg(test)]
pub(crate) mod made_up;
pub(crate) mod not_read;
pub(crate) mod to_index;
