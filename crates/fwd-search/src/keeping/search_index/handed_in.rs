//! What is handed to the search index: a record, a relation, and everything the store holds in a sweep. Each is
//! compared by its version and written only when it changed.

pub mod record;
pub mod relation;
pub mod sweep;

/// What handing a record or a relation in did to the search index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handed {
    /// Nothing was written: the search index held it with this version, or it is one that is not
    /// held and was not, a deleted message or a relation of a kind that gives nothing.
    Unchanged,
    /// It was written: a record's row, with its words if its title or its body had changed, or
    /// what a relation gives.
    Written,
    /// It was taken out: a message that was deleted since, or a relation whose kind was set to one
    /// that gives nothing.
    TakenOut,
}
