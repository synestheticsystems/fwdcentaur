//! fwd's records as a search needs them: `fwd-search` finds records by their words and by what they are tied to,
//! and knows nothing of how fwd stores one.
//!
//! Whoever fills its search index reads each record and each relation from the store and hands it in (`to_index`).
//! An answer names its records by their ids, and what its lines say of them is read from the store as they are
//! printed (`to_print`).

#[cfg(test)]
pub(crate) mod made_up;
pub(crate) mod not_read;
pub(crate) mod to_index;
pub(crate) mod to_print;
