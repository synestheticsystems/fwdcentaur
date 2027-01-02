//! Which decision replaced which: what a `supersedes` relation gives while it holds, from the newer
//! decision to the older.
//!
//! It is no tie. A replaced decision is no thing of the one that replaced it by that relation, so
//! it lends nothing to what a result shares with a searcher. It is held so that a search can give
//! a replaced decision's line to the decision in force.

use super::handed_in::relation::VersionedRelation;
use rusqlite::{params, Transaction};

/// Writes that the record `relation` starts at replaced the one it ends at.
pub(super) fn write(tx: &Transaction<'_>, relation: &VersionedRelation<'_>) -> rusqlite::Result<()> {
    tx.prepare_cached("INSERT INTO replacement (newer, older, relation) VALUES (?1, ?2, ?3)")?.execute(params![
        relation.from,
        relation.to,
        relation.id
    ])?;
    Ok(())
}

/// Forgets the replacement that the relation `relation` gave.
pub(super) fn forget(tx: &Transaction<'_>, relation: &str) -> rusqlite::Result<()> {
    tx.prepare_cached("DELETE FROM replacement WHERE relation = ?1")?.execute([relation])?;
    Ok(())
}
