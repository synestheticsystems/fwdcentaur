//! What is of likeness: making a record's vector and checking it (`embedding`), the plain table that keeps every vector
//! (`vector_table`), finding the records that are nearest to a query (`nearest_records`), and the vote of the nearest
//! tasks for a scope (`scope_vote`). The ask that a search makes of these is the search's own
//! (`search/candidates/likeness.rs`).

pub mod embedding;
pub mod nearest_records;
pub mod scope_vote;
pub mod vector_table;
