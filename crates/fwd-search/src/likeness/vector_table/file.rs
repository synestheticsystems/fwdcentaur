//! The table's file: opening it, what of a file that stands at the path is refused, and the checks that a file
//! passes before it is used. What it holds is whose vectors they are (`file/made_by.rs`) and a row for each record
//! (`file/row.rs`).

mod layout;
pub(super) mod made_by;
pub(super) mod row;

use super::error::VectorTableError;
use super::Opening;
use crate::keeping::derived_file::{self, says_that_the_file_is_damaged, Found};
use crate::keeping::only_filler::OnlyFiller;
use fwd_core::search_contract::modules::embedder::Fingerprint;
use layout::{Layout, NotCarriedOver, THIS_BUILDS};
use made_by::{ModelInOrder, OpenedBy, Settled};
use rusqlite::{Connection, Transaction};
use std::path::Path;
use std::time::Duration;

/// How long a connection waits at a lock another holds before it gives up. It is rusqlite's own default, set
/// here all the same so that sharing the file does not rest on a default.
const WAIT_AT_A_LOCK: Duration = Duration::from_secs(5);

/// The file, open to be filled by this process alone.
pub(super) struct OpenFile {
    pub(super) conn: Connection,
    /// Whose vectors it holds.
    pub(super) fingerprint: Fingerprint,
    pub(super) opening: Opening,
    _only_filler: OnlyFiller,
}

/// Opens the file at `path` as this build lays it out.
pub(super) fn open(path: &Path, model: &ModelInOrder, by: OpenedBy) -> Result<OpenFile, VectorTableError> {
    open_as(path, model, by, &THIS_BUILDS)
}

/// Opens the file at `path` as one of `layout`. Whatever is written to it is written in one transaction, so an
/// error leaves the file as it was.
fn open_as(path: &Path, model: &ModelInOrder, by: OpenedBy, layout: &Layout) -> Result<OpenFile, VectorTableError> {
    let bring_in_order = |tx: &Transaction<'_>, found| bring_in_order(tx, path, found, model, by, layout);
    let (conn, only_filler, (fingerprint, opening)) =
        derived_file::open_to_fill(path, layout.mark(), WAIT_AT_A_LOCK, bring_in_order)?;
    Ok(OpenFile { conn, fingerprint, opening, _only_filler: only_filler })
}

/// A connection of its own to the file at `path`, which is open to be filled, by which it is only read.
pub(super) fn open_to_read(path: &Path) -> Result<Connection, VectorTableError> {
    Ok(derived_file::open_to_read(path, WAIT_AT_A_LOCK)?)
}

/// Lays a new file out, or carries an older one over, checks the file, and settles whose vectors it holds.
fn bring_in_order(
    tx: &Transaction<'_>,
    path: &Path,
    found: Found,
    model: &ModelInOrder,
    by: OpenedBy,
    layout: &Layout,
) -> Result<(Fingerprint, Opening), VectorTableError> {
    let failed = |source| VectorTableError::of_sqlite(path, source);
    match found {
        Found::Nothing => layout.lay_out(tx).map_err(failed)?,
        Found::OlderLayout(found) => {
            carry_over(tx, path, layout, found)?;
            check_the_whole(tx, path)?;
        }
        _ => check_the_whole(tx, path)?,
    }
    let Settled { held, emptied_of } = made_by::settle(tx, path, model, by)?;
    let rows_dropped = drop_damaged_rows(tx, held.numbers).map_err(failed)?;
    Ok((held, Opening { emptied_of, rows_dropped }))
}

fn carry_over(tx: &Transaction<'_>, path: &Path, layout: &Layout, found: i32) -> Result<(), VectorTableError> {
    layout.carry_over(tx, found).map_err(|why| match why {
        NotCarriedOver::Sqlite(source) if says_that_the_file_is_damaged(&source) => {
            VectorTableError::of_sqlite(path, source)
        }
        why => {
            let (path, built) = (path.to_path_buf(), layout.version);
            VectorTableError::NotCarriedOver { path, found, built, why: why.to_string() }
        }
    })
}

/// SQLite's own check of the whole file, which sees a page that is damaged and an index that is not level with
/// its table. What a vector's bytes say it cannot see.
fn check_the_whole(tx: &Transaction<'_>, path: &Path) -> Result<(), VectorTableError> {
    let first_said: String = tx
        .query_row("PRAGMA integrity_check(1)", [], |row| row.get(0))
        .map_err(|source| VectorTableError::of_sqlite(path, source))?;
    if first_said != "ok" {
        return Err(VectorTableError::Damaged { path: path.to_path_buf(), what: first_said });
    }
    Ok(())
}

/// Drops each row that is no record's vector, where vectors have `numbers` numbers, and says how many there were.
/// The record of such a row waits for the model again.
fn drop_damaged_rows(tx: &Transaction<'_>, numbers: usize) -> rusqlite::Result<usize> {
    let mut every_row = tx.prepare(row::EVERY_ROW)?;
    let mut rows = every_row.query([])?;
    let mut damaged: Vec<i64> = Vec::new();
    while let Some(row) = rows.next()? {
        if row::read(row, numbers)?.is_err() {
            damaged.push(row.get(5)?);
        }
    }
    let mut drop_row = tx.prepare("DELETE FROM vector WHERE rowid = ?1")?;
    for row in &damaged {
        drop_row.execute([row])?;
    }
    Ok(damaged.len())
}

#[cfg(test)]
mod tests;
