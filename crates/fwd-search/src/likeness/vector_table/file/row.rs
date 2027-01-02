//! One row of the table: the facts of a record's vector and its numbers, and when a row is damaged.
//!
//! SQLite's own check of a file is of how the file is built, and a blob may hold anything. So whatever reads a
//! vector reads the row here, where it is looked at.

use fwd_core::search_contract::bounds::SearchedKind;
use fwd_core::search_contract::modules::embedded_text::TextHash;
use fwd_core::search_contract::modules::vector::Vector;
use fwd_core::search_contract::modules::vector_index::{RecordVector, VectorFacts};
use rusqlite::types::ValueRef;
use rusqlite::Row;

/// Every row as [`read`] takes it, with its number in the table last: of a damaged one even the record may be no
/// text.
pub(in crate::likeness::vector_table) const EVERY_ROW: &str =
    "SELECT record, text_hash, project, kind, numbers, rowid FROM vector";

/// The row of one record, as [`read`] takes it.
pub(in crate::likeness::vector_table) const ROW_OF: &str =
    "SELECT record, text_hash, project, kind, numbers FROM vector WHERE record = ?1";

/// A row that is no record's vector. Whose it was, or what the vector was, nobody can tell from it.
#[derive(Debug, PartialEq, Eq)]
pub(in crate::likeness::vector_table) struct Damaged;

/// Reads a row of [`EVERY_ROW`] or [`ROW_OF`], whose vector is to have `numbers` numbers. It is damaged where the vector has
/// another count of them, where one is infinite or no number or all are nothing, where the hash is no hash, where
/// the kind is none that is searched, and where a text is no text.
pub(in crate::likeness::vector_table) fn read(
    row: &Row<'_>,
    numbers: usize,
) -> rusqlite::Result<Result<RecordVector, Damaged>> {
    let (facts, held) = (facts(row)?, row.get_ref(4)?);
    Ok(facts.and_then(|facts| Ok(RecordVector { facts, vector: vector(held, numbers)? })))
}

/// The facts of a row, from its first four columns. It is damaged as [`read`] says, but for the numbers.
pub(in crate::likeness::vector_table) fn facts(row: &Row<'_>) -> rusqlite::Result<Result<VectorFacts, Damaged>> {
    let (record, text_hash, project, kind) = (row.get_ref(0)?, row.get_ref(1)?, row.get_ref(2)?, row.get_ref(3)?);
    let facts = || {
        Some(VectorFacts {
            record: record.as_str().ok()?.to_owned(),
            text_hash: TextHash(text_hash.as_blob().ok()?.try_into().ok()?),
            project: project.as_str().ok()?.to_owned(),
            kind: SearchedKind::of_word(kind.as_str().ok()?)?,
        })
    };
    Ok(facts().ok_or(Damaged))
}

/// The numbers that a row of [`ROW_OF`] holds, to the last bit, and none for a record whose text gives none. It is
/// damaged as [`read`] says.
pub(in crate::likeness::vector_table) fn numbers(
    row: &Row<'_>,
    numbers: usize,
) -> rusqlite::Result<Result<Option<Vec<f32>>, Damaged>> {
    let (facts, held) = (facts(row)?, row.get_ref(4)?);
    Ok(facts.and_then(|_| {
        // Looked at as a vector, and given as it is held.
        vector(held, numbers)?.map(|_| numbers_held(held)).transpose()
    }))
}

/// The vector that `held` is, and none for a record whose text gives none.
fn vector(held: ValueRef<'_>, numbers: usize) -> Result<Option<Vector>, Damaged> {
    if held == ValueRef::Null {
        return Ok(None);
    }
    let held = numbers_held(held)?;
    if held.len() != numbers {
        return Err(Damaged);
    }
    // Numbers that are all nothing give no vector, and a record without one has null here.
    Vector::of(held).ok().flatten().map(Some).ok_or(Damaged)
}

fn numbers_held(held: ValueRef<'_>) -> Result<Vec<f32>, Damaged> {
    let (each, left_over) = held.as_blob().map_err(|_| Damaged)?.as_chunks();
    match left_over.is_empty() {
        true => Ok(each.iter().map(|number| f32::from_le_bytes(*number)).collect()),
        false => Err(Damaged),
    }
}

/// The numbers of `vector` as a row holds them.
pub(in crate::likeness::vector_table) fn numbers_as_held(vector: &Vector) -> Vec<u8> {
    vector.numbers().iter().flat_map(|number| number.to_le_bytes()).collect()
}
