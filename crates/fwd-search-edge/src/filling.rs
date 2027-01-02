//! Filling the index: the half of the contract that one process has, by one handle.

use crate::vector_index::VectorIndex;
use fwd_core::search_contract::bounds::SearchedKind;
use fwd_core::search_contract::modules::embedder::Fingerprint;
use fwd_core::search_contract::modules::vector_index::{FillVectorIndex, RecordVector, VectorFacts, VectorIndexError};
use std::collections::HashMap;
use std::sync::Arc;

#[cfg(test)]
mod tests;

/// How many records go to the database in one operation.
const PUT_AT_ONCE: usize = 1_000;

/// The handle by which a vector index is filled. There is one for each opening.
///
/// After an error of a write, [`FillVectorIndex::held`] says what the index holds: the write may have done a part of
/// what it was asked. After a fault that made its database useless every call is an error, until the index was dropped
/// with all its handles and opened anew.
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
        let made = last_of_each_record(made);
        let vectors = made.iter().filter(|made| made.vector.is_some()).count();
        self.index.write(vectors, |store, held| {
            if made.is_empty() {
                return Ok(());
            }
            for part in made.chunks(PUT_AT_ONCE) {
                let points = held.as_points(part);
                store.put(&points)?;
                held.put(&points);
            }
            store.flush()
        })
    }

    fn change_facts(&mut self, record: &str, project: &str, kind: SearchedKind) -> Result<(), VectorIndexError> {
        self.index.write(1, |store, held| {
            let is_another = |facts: &VectorFacts| facts.project != project || facts.kind != kind;
            let Some(number) = held.get(record).filter(|held| is_another(&held.facts)).map(|held| held.number) else {
                return Ok(());
            };
            store.change_facts(number, project, kind)?;
            held.change_facts(record, project, kind);
            store.flush()
        })
    }

    fn take_out(&mut self, records: &[&str]) -> Result<(), VectorIndexError> {
        self.index.write(0, |store, held| {
            let numbers: Vec<u64> = records.iter().filter_map(|record| Some(held.get(record)?.number)).collect();
            if numbers.is_empty() {
                return Ok(());
            }
            store.take_out(&numbers)?;
            held.take_out(records);
            store.flush()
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
