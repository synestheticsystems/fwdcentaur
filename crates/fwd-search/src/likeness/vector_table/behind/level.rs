//! Bringing an index level with the table before it is put behind it.
//!
//! An index falls behind when the table was written and it was not: a write broke off between the two, the table let
//! it go, or it is a new one that holds nothing. The table has every vector, so the index is brought level from it
//! with no call to a model. The two are compared by what each holds of a record, which is its id, the hash of its
//! text, its project and its kind, and not by the numbers.

use crate::likeness::vector_table::file::row;
use crate::likeness::vector_table::VectorTable;
use fwd_core::search_contract::modules::vector_index::{FillVectorIndex, RecordVector, VectorFacts, VectorIndexError};
use std::collections::HashMap;

/// How many vectors are read from the file and put into an index at a time, so that never all of them are in
/// memory at once. Nobody asks such an index yet, so the bound on what may wait to be prepared
/// (`MOST_BEFORE_PREPARING` in the contract) is none here.
const PUT_AT_ONCE: usize = 1_000;

/// What became of an index that was to be brought level with the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use = "an index that failed is not to be put behind the table"]
pub enum Levelled {
    /// It is level, but for the records that `damaged` counts. So many records were put, and so many `changed`,
    /// which is given other facts. `taken_out` counts those that the table does not have. `damaged` counts those
    /// that the index goes without, since it lacked the vectors of their texts and the numbers that the table has of
    /// them are damaged. An older vector of such a record, where the index had one, went too.
    Level { put: usize, changed: usize, taken_out: usize, damaged: usize },
    /// It failed, and is not to be put behind the table. The failure waits in [`VectorTable::take_failure`].
    IndexFailed,
}

/// Whose error ended the levelling. Both are of one type.
enum Stopped {
    ByTheTable(VectorIndexError),
    ByTheIndex(VectorIndexError),
}

/// What an index lacks of being level with the table. Each record is in one of the three at the most.
struct Differences {
    to_put: Vec<VectorFacts>,
    to_change: Vec<VectorFacts>,
    to_take_out: Vec<String>,
}

impl Differences {
    fn between(in_the_table: Vec<VectorFacts>, in_the_index: Vec<VectorFacts>) -> Differences {
        let mut in_the_index: HashMap<String, VectorFacts> =
            in_the_index.into_iter().map(|facts| (facts.record.clone(), facts)).collect();
        let (mut to_put, mut to_change) = (Vec::new(), Vec::new());
        for facts in in_the_table {
            match in_the_index.remove(&facts.record) {
                Some(held) if held == facts => {}
                Some(held) if held.text_hash == facts.text_hash => to_change.push(facts),
                _ => to_put.push(facts),
            }
        }
        // What is left the table does not have.
        Differences { to_put, to_change, to_take_out: in_the_index.into_keys().collect() }
    }
}

/// What the table has of some records.
#[derive(Default)]
struct WithTheirVectors<'a> {
    sound: Vec<RecordVector>,
    /// The records whose rows were damaged since the table was opened.
    of_damaged_rows: Vec<&'a str>,
}

impl VectorTable {
    /// Compares `index`, which is open and not yet behind the table, with the table, and brings it level.
    ///
    /// An error is the table's own, and a closed table gives one. An index of another model's vectors is refused: a
    /// hash can be equal though another model made the vector.
    ///
    /// It is the first of three steps. The index is prepared next, on the index itself and not through the table,
    /// and may then be asked whatever its caller wants to see of it. [`Self::set_index`] comes last. So no search
    /// gets to an index that is not level. Nothing is written to the table between the first step and the last,
    /// since the index would not hear of it.
    pub fn level_index(&mut self, index: &mut dyn FillVectorIndex) -> Result<Levelled, VectorIndexError> {
        self.level_in_parts_of(PUT_AT_ONCE, index)
    }

    fn level_in_parts_of(
        &mut self,
        put_at_once: usize,
        index: &mut dyn FillVectorIndex,
    ) -> Result<Levelled, VectorIndexError> {
        self.open_for(index)?;
        match self.bring_level(put_at_once, index) {
            Ok(levelled) => Ok(levelled),
            Err(Stopped::ByTheTable(error)) => Err(error),
            Err(Stopped::ByTheIndex(error)) => {
                self.asks.shared().behind.keep(error);
                Ok(Levelled::IndexFailed)
            }
        }
    }

    /// Everything is decided from one comparison before anything is written, so that what is written here is not
    /// taken for a difference.
    fn bring_level(&self, put_at_once: usize, index: &mut dyn FillVectorIndex) -> Result<Levelled, Stopped> {
        let in_the_index = index.held().map_err(Stopped::ByTheIndex)?;
        let in_the_table = self.held().map_err(Stopped::ByTheTable)?;
        let Differences { to_put, to_change, to_take_out } = Differences::between(in_the_table, in_the_index);
        if !to_take_out.is_empty() {
            let records: Vec<&str> = to_take_out.iter().map(String::as_str).collect();
            index.take_out(&records).map_err(Stopped::ByTheIndex)?;
        }
        for VectorFacts { record, project, kind, .. } in &to_change {
            index.change_facts(record, project, *kind).map_err(Stopped::ByTheIndex)?;
        }
        let (mut put, mut damaged) = (0, 0);
        for part in to_put.chunks(put_at_once) {
            let WithTheirVectors { sound, of_damaged_rows } =
                self.with_their_vectors(part).map_err(Stopped::ByTheTable)?;
            if !sound.is_empty() {
                index.put(&sound).map_err(Stopped::ByTheIndex)?;
            }
            if !of_damaged_rows.is_empty() {
                // The index may have a vector of an earlier text, under a project that the record has left.
                index.take_out(&of_damaged_rows).map_err(Stopped::ByTheIndex)?;
            }
            (put, damaged) = (put + sound.len(), damaged + of_damaged_rows.len());
        }
        Ok(Levelled::Level { put, changed: to_change.len(), taken_out: to_take_out.len(), damaged })
    }

    /// The rows of these records, without those whose numbers were damaged since the table was opened. Such a row is
    /// not put as one without a vector. Its record gets another vector once the table was opened anew, under the same
    /// hash, and an index that held that hash already would be taken for level and never get it.
    fn with_their_vectors<'a>(&self, records: &'a [VectorFacts]) -> Result<WithTheirVectors<'a>, VectorIndexError> {
        let numbers = self.fingerprint().numbers;
        self.reading(|conn| {
            let mut row_of = conn.prepare_cached(row::ROW_OF)?;
            let mut with = WithTheirVectors::default();
            for VectorFacts { record, .. } in records {
                match row_of.query_row([record], |row| row::read(row, numbers))? {
                    Ok(row) => with.sound.push(row),
                    Err(row::Damaged) => with.of_damaged_rows.push(record),
                }
            }
            Ok(with)
        })
    }
}

#[cfg(test)]
mod tests;
