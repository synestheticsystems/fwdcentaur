//! The table's file: opening it, what of a file that stands at the path is refused, and the checks that a file
//! passes before it is used. What it holds is whose vectors they are (`file/made_by.rs`) and a row for each record
//! (`file/row.rs`).

mod layout;
pub(super) mod made_by;
pub(super) mod row;

use super::error::VectorTableError;
use super::Opening;
use crate::keeping::derived_file::{self, Found};
use crate::keeping::only_filler::OnlyFiller;
use fwd_core::search_contract::modules::embedder::Fingerprint;
use layout::{Layout, NotCarriedOver, THIS_BUILDS};
use made_by::{ModelInOrder, OpenedBy, Settled};
use rusqlite::{Connection, Transaction};
use std::path::Path;
use std::time::Duration;

/// How long the connection that fills the file waits at a lock another holds before it gives up. It is rusqlite's own
/// default, set here all the same so that sharing the file does not rest on a default.
const FILLER_WAITS_AT_A_LOCK: Duration = Duration::from_secs(5);

/// How long the connection by which the table is read waits at one. A search has somebody waiting for it, and every
/// other search of the table waits behind it meanwhile, since one of them reads at a time. It is as long as a search
/// waits at a lock on the file of words.
const READER_WAITS_AT_A_LOCK: Duration = Duration::from_millis(250);

/// The file, open to be filled by this process alone.
pub(super) struct OpenFile {
    pub(super) conn: Connection,
    /// Whose vectors it holds.
    pub(super) fingerprint: Fingerprint,
    pub(super) opening: Opening,
    _only_filler: OnlyFiller,
}

/// Opens the file at `path` as this build lays it out, to be filled, and gives with it a connection of its own by
/// which the file is only read.
pub(super) fn open(
    path: &Path,
    model: &ModelInOrder,
    by: OpenedBy,
) -> Result<(OpenFile, Connection), VectorTableError> {
    open_as(path, model, by, &THIS_BUILDS)
}

/// Opens the file at `path` as one of `layout`. Its journal mode is set first, which can be part of no transaction.
/// Whatever else is written to it is written in one transaction, which is the last that can fail. So an error leaves
/// every vector where it was, and what an opening emptied or dropped is always told.
fn open_as(
    path: &Path,
    model: &ModelInOrder,
    by: OpenedBy,
    layout: &Layout,
) -> Result<(OpenFile, Connection), VectorTableError> {
    let bring_in_order = |tx: &Transaction<'_>, found| {
        let reads = open_to_read(path)?;
        Ok::<_, VectorTableError>((reads, bring_in_order(tx, path, found, model, by, layout)?))
    };
    let (conn, only_filler, (reads, (fingerprint, opening))) =
        derived_file::open_to_fill(path, layout.mark(), FILLER_WAITS_AT_A_LOCK, bring_in_order)?;
    Ok((OpenFile { conn, fingerprint, opening, _only_filler: only_filler }, reads))
}

/// A connection to the file at `path`, which is there already, by which it is only read.
fn open_to_read(path: &Path) -> Result<Connection, VectorTableError> {
    Ok(derived_file::open_to_read(path, READER_WAITS_AT_A_LOCK)?)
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

/// Carries the file over. Only what would stop it whenever it was tried is told as a table that could not be carried
/// over, with what to do to go on without its vectors. Of a lock or a full disk nobody is to delete a file.
fn carry_over(tx: &Transaction<'_>, path: &Path, layout: &Layout, found: i32) -> Result<(), VectorTableError> {
    layout.carry_over(tx, found).map_err(|why| match why {
        NotCarriedOver::Sqlite(source) => VectorTableError::of_sqlite(path, source),
        NotCarriedOver::NoStep | NotCarriedOver::NotWhole { .. } | NotCarriedOver::Statement(_) => {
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
