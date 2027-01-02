//! Keeping the indexes: the search index itself (`search_index`), what holds it and the vector index level with the
//! store (`filling`), and what every file of derived data is held to, which one process fills at a time
//! (`derived_file`, `only_filler`).

pub(crate) mod derived_file;
pub mod filling;
pub(crate) mod only_filler;
pub mod search_index;
