//! Filling the index: the half of the contract that one process has, by one handle.

use crate::vector_index::VectorIndex;
use fwd_core::search_contract::bounds::SearchedKind;
use fwd_core::search_contract::modules::embedder::Fingerprint;
use fwd_core::search_contract::modules::vector_index::{FillVectorIndex, RecordVector, VectorFacts, VectorIndexError};
use std::collections::HashMap;
use std::sync::Arc;

#[cfg(test)]
mod tests;

/// How many vectors go to the database in one operation.
const PUT_AT_ONCE: usize = 1_000;

/// The handle by which a vector index is filled. There is one for each opening.
///
/// The first error of its database in a write or in a building closes the index, and so does a panic there in any call,
/// an ask's among them. Every call is an error from then on, until the index was dropped with all its handles and
/// opened anew.
pub struct FilledIndex {
    index: Arc<VectorIndex>,
}

impl FilledIndex {
    pub(crate) fn of(index: Arc<VectorIndex>) -> FilledIndex {
        FilledIndex { index }
    }
}

impl FillVectorIndex for FilledIndex {
    fn fingerprint(&self) -> &Fingerprint {
        &self.index.holds
    }

    fn held(&self) -> Result<Vec<VectorFacts>, VectorIndexError> {
        let kept = self.index.read()?;
        let (_, held) = kept.open()?;
        Ok(held.all().cloned().collect())
    }

    fn held_for(&self, record: &str) -> Result<Option<VectorFacts>, VectorIndexError> {
        let kept = self.index.read()?;
        let (_, held) = kept.open()?;
        Ok(held.get(record).map(|record| record.facts.clone()))
    }

    fn put(&mut self, made: &[RecordVector]) -> Result<(), VectorIndexError> {
        self.refuse_vectors_of_another_length(made)?;
        let last = last_of_each_record(made).into_iter();
        let (with_a_vector, without): (Vec<_>, Vec<_>) = last.partition(|made| made.vector.is_some());
        self.index.write(|store, held| {
            for part in with_a_vector.chunks(PUT_AT_ONCE) {
                let points = held.as_points(part);
                store.put(&points)?;
                held.put(&points);
            }
            // The text of a record may have come to give no vector, and the database is then to find the old one no
            // more.
            let had_one: Vec<u64> = without.iter().filter_map(|made| held.number_of(&made.facts.record)).collect();
            if !had_one.is_empty() {
                store.take_out(&had_one)?;
            }
            without.iter().for_each(|made| held.put_without_a_vector(&made.facts));
            if with_a_vector.is_empty() && had_one.is_empty() {
                return Ok(());
            }
            store.flush()
        })
    }

    fn change_facts(&mut self, record: &str, project: &str, kind: SearchedKind) -> Result<(), VectorIndexError> {
        self.index.write(|store, held| {
            let is_another = |facts: &VectorFacts| facts.project != project || facts.kind != kind;
            let Some(changes) = held.get(record).filter(|held| is_another(&held.facts)) else {
                return Ok(());
            };
            if let Some(number) = changes.number {
                store.change_facts(number, project, kind)?;
                store.flush()?;
            }
            held.change_facts(record, project, kind);
            Ok(())
        })
    }

    fn take_out(&mut self, records: &[&str]) -> Result<(), VectorIndexError> {
        self.index.write(|store, held| {
            let numbers: Vec<u64> = records.iter().filter_map(|record| held.number_of(record)).collect();
            if !numbers.is_empty() {
                store.take_out(&numbers)?;
                store.flush()?;
            }
            held.take_out(records);
            Ok(())
        })
    }

    fn prepare(&mut self) -> Result<(), VectorIndexError> {
        self.index.build()
    }
}

impl FilledIndex {
    fn refuse_vectors_of_another_length(&self, made: &[RecordVector]) -> Result<(), VectorIndexError> {
        let holds = &self.index.holds;
        for RecordVector { facts, vector } in made {
            let numbers = vector.as_ref().map_or(holds.numbers, |vector| vector.numbers().len());
            if numbers != holds.numbers {
                let record = &facts.record;
                let what = format!(
                    "the vector of {record} has {numbers} numbers, and the vector index holds those of {holds}"
                );
                return Err(VectorIndexError::Failed { what, cause: None });
            }
        }
        Ok(())
    }
}

/// The rows of `made` without those that a later one of the same record takes the place of.
fn last_of_each_record(made: &[RecordVector]) -> Vec<&RecordVector> {
    let last: HashMap<&str, usize> = (0..).zip(made).map(|(at, made)| (made.facts.record.as_str(), at)).collect();
    let is_the_last = |(at, made): &(usize, &RecordVector)| last.get(made.facts.record.as_str()) == Some(at);
    (0..).zip(made).filter(is_the_last).map(|(_, made)| made).collect()
}
