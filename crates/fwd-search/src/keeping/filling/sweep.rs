//! A sweep of both indexes: everything the store holds is handed in once, and then what it did not meet goes, and
//! what has no vector of its text waits for one.

use super::waiting::Waiting;
use super::{has_moved, to_be_held, Filling, FillingError};
use crate::keeping::search_index::handed_in::record::VersionedRecord;
use crate::keeping::search_index::handed_in::relation::VersionedRelation;
use crate::keeping::search_index::handed_in::sweep::{Sweep, Swept};
use crate::keeping::search_index::handed_in::Handed;
use crate::keeping::search_index::FailedFor;
use fwd_core::search_contract::modules::vector_index::{FillVectorIndex, VectorFacts, MOST_BEFORE_PREPARING};
use std::collections::{BTreeMap, BTreeSet};

/// A sweep of both indexes under way: everything the store holds is handed in through it, or named as what
/// could not be read, and what it did not meet is taken out of both when it ends.
///
/// The vector index is written only as the sweep ends. What was handed in through one that is dropped
/// stands all the same: a record that was written waits for its vector, until it is seen that the one
/// that is held is of the same text. A deleted message waits no more, and its vector stays until a sweep
/// ends. Nothing is taken out for not having been met. One that the file of words failed can only be dropped
/// ([`Sweep`]).
pub struct FillingSweep<'filling, V> {
    sweep: Sweep<'filling>,
    vector_index: &'filling mut V,
    waiting: &'filling mut Waiting,
    /// What the vector index is to hold for each record that was handed in.
    met: BTreeMap<String, VectorFacts>,
    /// The records that are in the store and could not be read, or were refused, and were not taken in either.
    not_read: BTreeSet<String>,
}

impl<V: FillVectorIndex> Filling<V> {
    /// Begins a sweep of both indexes. It is ended only once everything the store holds was handed in, or
    /// told of as what could not be read, or it takes out what was left. What a live query holds may be less
    /// than that ([`crate::keeping::filling`]). Of a record that is handed in twice the later one stands, whatever
    /// its version, so what changed since the store began to be read is handed in after what was read. For
    /// `drift_allowed` see [`SearchIndex::sweep`](crate::SearchIndex::sweep).
    pub fn sweep(&mut self, drift_allowed: f64) -> Result<FillingSweep<'_, V>, FillingError> {
        let sweep = self.search_index.sweep(drift_allowed)?;
        Ok(FillingSweep {
            sweep,
            vector_index: &mut self.vector_index,
            waiting: &mut self.waiting,
            met: BTreeMap::new(),
            not_read: BTreeSet::new(),
        })
    }
}

impl<V: FillVectorIndex> FillingSweep<'_, V> {
    /// Hands `record` in and counts it as met. A deleted message is not in the store for a search, so
    /// it is not met, though the sweep may have met it before it was deleted. One that the search index refuses
    /// for itself alone counts as one that could not be read ([`Self::could_not_be_read`]).
    pub fn hand_in(&mut self, record: &VersionedRecord<'_>) -> Result<Handed, FillingError> {
        let is_first_met = !self.sweep.has_met(record.id);
        let handed = self.sweep.hand_in(record).inspect_err(|failed| {
            if is_first_met && failed.failed_for() == FailedFor::OneRecord {
                self.not_read.insert(record.id.to_owned());
            }
        })?;
        self.not_read.remove(record.id);
        match to_be_held(record) {
            None => {
                self.met.remove(record.id);
                self.waiting.strike_off(record.id);
            }
            Some(wanted) => {
                self.met.insert(record.id.to_owned(), wanted.clone());
                // Of one that was not written, whether it waits is worked out as the sweep ends, or is known from
                // before.
                if handed == Handed::Written {
                    self.waiting.add(wanted);
                }
            }
        }
        Ok(handed)
    }

    /// Hands `relation` in and counts it as met.
    pub fn hand_in_relation(&mut self, relation: &VersionedRelation<'_>) -> Result<Handed, FillingError> {
        Ok(self.sweep.hand_in_relation(relation)?)
    }

    /// Counts the record with the id `record` as met, though it could not be read, since it is in the store and
    /// not gone. What is held of it stands, its words, its ties and its vector, and if it waits for a vector it
    /// waits on. Of one that this sweep is handed as well, before this or after it, what was handed in stands.
    /// What it means for the words that have drifted, [`Sweep::could_not_be_read`] says.
    pub fn could_not_be_read(&mut self, record: &str) {
        if !self.sweep.has_met(record) {
            self.not_read.insert(record.to_owned());
        }
        self.sweep.could_not_be_read(record);
    }

    /// Counts the relation with the id `relation` as met, though it could not be read, and what it gave stands.
    pub fn relation_could_not_be_read(&mut self, relation: &str) {
        self.sweep.relation_could_not_be_read(relation);
    }

    /// Ends the sweep: what it did not meet is taken out of the search index and then out of the vector
    /// index, a vector whose record has moved is held under its new project, and every record it met that has no
    /// vector of its text waits for one, whether or not it has moved. The vector index may be asked meanwhile, so it
    /// is prepared after each [`MOST_BEFORE_PREPARING`] of those that have moved, and at the end.
    pub fn end(self) -> Result<Swept, FillingError> {
        let FillingSweep { sweep, vector_index, waiting, mut met, not_read } = self;
        let swept = sweep.end()?;
        waiting.strike_off_all_but(|record| met.contains_key(record) || not_read.contains(record));
        let (mut gone, mut moved) = (Vec::new(), Vec::new());
        for held in vector_index.held()? {
            match met.get(&held.record) {
                None if not_read.contains(&held.record) => {}
                None => gone.push(held.record),
                Some(wanted) if held == *wanted => {
                    met.remove(&held.record);
                }
                Some(wanted) if has_moved(&held, wanted) => moved.push((held.text_hash, wanted.clone())),
                Some(_) => {}
            }
        }
        // All of what waits is known now, and stands whichever of the writes below fails. What has moved
        // waits until its facts are written, and one with a new text goes on waiting after that, for its vector.
        waiting.set(met, &not_read);
        for (nth, part) in moved.chunks(MOST_BEFORE_PREPARING).enumerate() {
            if nth > 0 {
                vector_index.prepare()?;
            }
            for (of_text, wanted) in part {
                vector_index.change_facts(&wanted.record, &wanted.project, wanted.kind)?;
                if *of_text == wanted.text_hash {
                    waiting.strike_off(&wanted.record);
                }
            }
        }
        if !gone.is_empty() {
            vector_index.take_out(&gone.iter().map(String::as_str).collect::<Vec<_>>())?;
        }
        // The last part of what has moved waits for this. It is called where nothing has moved as well, since a crash
        // after the last batch was written may have come before the index was made ready.
        vector_index.prepare()?;
        Ok(swept)
    }
}
