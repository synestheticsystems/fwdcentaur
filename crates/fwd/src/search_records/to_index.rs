//! fwd's records as the search index takes them: `record` for a record of each kind that is searched, `relation`
//! for a relation. What is read is one entity's own components, whichever project of the node it is in.
//!
//! Each is read at a version (`at_version`), so that a change made while it is read is handed in after it and
//! is never lost.

pub(crate) mod at_version;
pub(crate) mod record;
pub(crate) mod relation;
#[cfg(test)]
mod tests;
