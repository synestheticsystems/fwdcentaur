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
    /// It is level: so many were put, given other facts, and taken out.
    Level { put: usize, changed: usize, taken_out: usize },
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
        for part in to_put.chunks(put_at_once) {
            let rows = self.with_their_vectors(part).map_err(Stopped::ByTheTable)?;
            index.put(&rows).map_err(Stopped::ByTheIndex)?;
        }
        Ok(Levelled::Level { put: to_put.len(), changed: to_change.len(), taken_out: to_take_out.len() })
    }

    /// The rows of these records. One whose numbers were damaged since the table was opened has no vector here, as
    /// it has none for a search. Its record gets another once the table was opened anew.
    fn with_their_vectors(&self, records: &[VectorFacts]) -> Result<Vec<RecordVector>, VectorIndexError> {
        let numbers = self.fingerprint().numbers;
        self.reading(|conn| {
            let mut row_of = conn.prepare_cached(row::ROW_OF)?;
            let with_its_vector = |facts: &VectorFacts| -> rusqlite::Result<RecordVector> {
                let read = row_of.query_row([&facts.record], |row| row::read(row, numbers))?;
                Ok(RecordVector { facts: facts.clone(), vector: read.ok().and_then(|row| row.vector) })
            };
            records.iter().map(with_its_vector).collect()
        })
    }
}

#[cfg(test)]
mod tests;
