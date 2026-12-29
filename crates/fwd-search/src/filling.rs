//! Keeping the search index and the vector index level with the store.
//!
//! Whoever keeps them current hands every record and every relation in here, and one comparison
//! decides what is written: by its version for the search index, and for the vector index by the hash
//! of the text a model is given of it. Most changes are of a status or an assignee, and end there.
//! What changed a record's text waits for the model.
//!
//! What waits is worked out and never stored. The vector index says which records it holds and from
//! which texts, a sweep says which records there are and their texts, and the difference waits. It is
//! kept in memory between the sweeps, so no list of it can be lost, and none can call a vector made
//! that is gone.
//!
//! The search index is written first and the vector index second, always. A crash between the two leaves
//! a vector of an older text, of a record that is gone or under a project the record has left, and the
//! next sweep mends each of them. What waits is brought level with the search index before the vector
//! index is asked for anything. So when the vector index fails, or a sweep is dropped, a record whose text
//! changed waits, and no batch that is on its way writes the vector of a text that is no longer there.
//!
//! A sweep is as whole as what was read for it. fwd hears of changes by Ankurah's live queries, and a live
//! query that is being opened reads its rows from the store first and is registered for changes after. What is
//! committed in between is neither among its rows nor told to it afterwards, and nothing says so, so the
//! indexes would go without it. Whoever keeps them has to know, then, whether anything could write while its
//! live queries opened. A first sweep rests on the live queries alone only where nothing could, as in a daemon
//! that opens them before it takes its first connection. Where others could, a second read of the store, made
//! once the queries are open, comes first.
//!
//! A model takes its time, so a batch goes in three steps, and nothing is held during the second:
//!
//! 1. [`Filling::batch`] is handed the waiting records as they stand in the store at that moment, and
//!    gives their texts;
//! 2. [`Batch::embed`] has the model make their vectors;
//! 3. [`Filling::put`] writes them, but for those of records that were edited or taken out meanwhile.
//!
//! No text keeps another from its vector. One that the model gives no numbers for is refused by itself
//! ([`MadeVectors::refused`]) and goes on waiting, and records have their turns in rounds
//! ([`Filling::next_waiting`]), so it stands behind the others. No record is ever given up: whoever runs
//! the model pauses after a batch that brought no vector, and does not go on for as long as one waits.

mod batch;
mod waiting;

pub use batch::{Batch, MadeVectors, RefusedRecord};

use crate::embedding::NoVectors;
use crate::search_index::handed_in::record::VersionedRecord;
use crate::search_index::handed_in::relation::VersionedRelation;
use crate::search_index::handed_in::sweep::{Sweep, Swept};
use crate::search_index::handed_in::Handed;
use crate::{Keeper, SearchIndex, SearchIndexError};
use fwd_core::search_contract::embedder::Fingerprint;
use fwd_core::search_contract::vector_index::{FillVectorIndex, RecordVector, VectorFacts, VectorIndexError};
use std::collections::BTreeMap;
use waiting::Waiting;

/// Why the two indexes were not brought level.
#[derive(Debug, thiserror::Error)]
pub enum FillingError {
    #[error(transparent)]
    SearchIndex(#[from] SearchIndexError),

    #[error(transparent)]
    VectorIndex(#[from] VectorIndexError),

    #[error(transparent)]
    Embedding(#[from] NoVectors),

    #[error("the vector index is open to hold the vectors of {held}, so {embedder} does not fill it")]
    AnotherModels { held: Box<Fingerprint>, embedder: Box<Fingerprint> },
}

/// The two indexes, open to be filled, and what waits for a vector.
pub struct Filling<V> {
    search_index: SearchIndex,
    vector_index: V,
    waiting: Waiting,
}

impl<V: FillVectorIndex> Filling<V> {
    /// Takes the two indexes. What waits is known once a sweep has ended.
    pub fn of(search_index: SearchIndex, vector_index: V) -> Filling<V> {
        Filling { search_index, vector_index, waiting: Waiting::default() }
    }

    /// Writes into the search index that `keeper` keeps it ([`SearchIndex::name_keeper`]).
    pub fn name_keeper(&mut self, keeper: &Keeper) -> Result<(), FillingError> {
        Ok(self.search_index.name_keeper(keeper)?)
    }

    /// Begins a sweep of both indexes. It is ended only once everything the store holds was handed in, or
    /// it takes out what was left, and what a live query holds may be less than that
    /// ([`crate::filling`]). Of a record that is handed in twice the later one stands, whatever its version,
    /// so what changed since the store began to be read is handed in after what was read. For
    /// `drift_allowed` see [`SearchIndex::sweep`].
    pub fn sweep(&mut self, drift_allowed: f64) -> Result<FillingSweep<'_, V>, FillingError> {
        let sweep = self.search_index.sweep(drift_allowed)?;
        Ok(FillingSweep {
            sweep,
            vector_index: &mut self.vector_index,
            waiting: &mut self.waiting,
            met: BTreeMap::new(),
        })
    }

    /// Whether a sweep is due again because the ranking by words has drifted past `drift_allowed`. A
    /// sweep alone brings it right, so whoever keeps the indexes for a long time asks this now and then,
    /// and not only when it starts.
    pub fn words_have_drifted(&self, drift_allowed: f64) -> Result<bool, FillingError> {
        Ok(self.search_index.words_have_drifted(drift_allowed)?)
    }

    /// Hands one changed record in, as it stands in the store. What that writes into the vector index does not
    /// keep it from being asked, so it is not prepared for each change.
    pub fn hand_in(&mut self, record: &VersionedRecord<'_>) -> Result<Handed, FillingError> {
        let (handed, _) = self.bring_level(record)?;
        Ok(handed)
    }

    /// Brings both indexes level with `record`, and says what that did to the search index and whether the vector
    /// index was written.
    fn bring_level(&mut self, record: &VersionedRecord<'_>) -> Result<(Handed, bool), FillingError> {
        let handed = self.search_index.hand_in(record)?;
        let mut vectors_written = false;
        let Some(wanted) = to_be_held(record) else {
            self.waiting.strike_off(record.id);
            if self.vector_index.held_for(record.id)?.is_some() {
                self.vector_index.take_out(&[record.id])?;
                vectors_written = true;
            }
            return Ok((handed, vectors_written));
        };
        self.waiting.add(wanted.clone());
        // Compared even when the search index held this very version: a write may have reached the
        // first index and not the second.
        let held = self.vector_index.held_for(record.id)?;
        if let Some(held) = held.filter(|held| held.text_hash == wanted.text_hash) {
            if held != wanted {
                self.vector_index.change_facts(record.id, &wanted.project, wanted.kind)?;
                vectors_written = true;
            }
            self.waiting.strike_off(record.id);
        }
        Ok((handed, vectors_written))
    }

    /// Hands one changed relation in, one that no longer holds among them. A relation has no text, so
    /// no vector changes.
    pub fn hand_in_relation(&mut self, relation: &VersionedRelation<'_>) -> Result<Handed, FillingError> {
        Ok(self.search_index.hand_in_relation(relation)?)
    }

    /// How many records wait for a vector, of every project together. One that was refused a vector is
    /// among them. None until a sweep has worked it out: before that no one knows which records there are,
    /// nor when the vector index failed as the only sweep so far compared them with it.
    pub fn waiting(&self) -> Option<usize> {
        self.waiting.count()
    }

    /// The ids of the records whose turn it is to get a vector, `at_most` of them, which have had their
    /// turn then: those that had the fewest with the text they have come first. Whoever runs the model
    /// reads them in the store and hands them to [`Self::batch`].
    pub fn next_waiting(&mut self, at_most: usize) -> Vec<String> {
        self.waiting.next(at_most)
    }

    /// The first step of a batch: hands `records` in, as they stand in the store now, and gives the
    /// texts of those that wait. One whose text says nothing is not a model's to embed: it is held with
    /// no vector, and waits no more. When any of it wrote into the vector index, that is prepared at the end,
    /// once.
    ///
    /// When the model then fails on the whole batch, no one can tell which of its texts it failed on. So
    /// whoever runs the model hands the records of that batch in again, each in a batch of its own, and
    /// only the one that the model fails on is left without a vector.
    pub fn batch(&mut self, records: &[VersionedRecord<'_>]) -> Result<Batch, FillingError> {
        let mut batch = Batch { for_index_of: self.vector_index.fingerprint().clone(), waiting: Vec::new() };
        let (mut blank, mut vectors_written) = (Vec::new(), false);
        for record in records {
            let (_, written) = self.bring_level(record)?;
            vectors_written |= written;
            let Some(wanted) = self.waiting.wanted(record.id) else { continue };
            let text = record.embedded_text();
            if text.is_blank() {
                blank.push(RecordVector { facts: wanted.clone(), vector: None });
            } else {
                batch.waiting.push((wanted.clone(), text));
            }
        }
        vectors_written |= !blank.is_empty();
        self.write(blank)?;
        if vectors_written {
            // The model may take long over the texts, or fail, and a search asks meanwhile.
            self.vector_index.prepare()?;
        }
        Ok(batch)
    }

    /// The third step of a batch: writes each vector for the record it was made for, if that record
    /// still waits with the same text, under the project and the kind it has by now. One that was
    /// edited meanwhile waits on, and one that was taken out stays out. Vectors of another model than the
    /// vector index is open for are refused: it may have been opened anew while they were made, and
    /// nothing would tell them from its own once they are in it.
    pub fn put(&mut self, made: MadeVectors) -> Result<(), FillingError> {
        let held = self.vector_index.fingerprint();
        if made.made_by != *held {
            let (held, embedder) = (Box::new(held.clone()), Box::new(made.made_by));
            return Err(FillingError::AnotherModels { held, embedder });
        }
        let still_waiting = made.vectors.into_iter().filter_map(|RecordVector { facts: made_for, vector }| {
            let wanted = self.waiting.wanted(&made_for.record)?;
            (wanted.text_hash == made_for.text_hash).then(|| RecordVector { facts: wanted.clone(), vector })
        });
        let still_waiting = still_waiting.collect();
        self.write(still_waiting)?;
        Ok(self.vector_index.prepare()?)
    }

    fn write(&mut self, made: Vec<RecordVector>) -> Result<(), FillingError> {
        if made.is_empty() {
            return Ok(());
        }
        self.vector_index.put(&made)?;
        for RecordVector { facts, .. } in &made {
            self.waiting.strike_off(&facts.record);
        }
        Ok(())
    }
}

/// A sweep of both indexes under way: everything the store holds is handed in through it, and what
/// neither index was handed is taken out of both when it ends.
///
/// The vector index is written only as the sweep ends. What was handed in through one that is dropped
/// stands all the same: a record that was written waits for its vector, until it is seen that the one
/// that is held is of the same text. A deleted message waits no more, and its vector stays until a sweep
/// ends. Nothing is taken out for not having been met.
pub struct FillingSweep<'filling, V> {
    sweep: Sweep<'filling>,
    vector_index: &'filling mut V,
    waiting: &'filling mut Waiting,
    /// What the vector index is to hold for each record met.
    met: BTreeMap<String, VectorFacts>,
}

impl<V: FillVectorIndex> FillingSweep<'_, V> {
    /// Hands `record` in and counts it as met. A deleted message is not in the store for a search, so
    /// it is not met, though the sweep may have met it before it was deleted.
    pub fn hand_in(&mut self, record: &VersionedRecord<'_>) -> Result<Handed, FillingError> {
        // Met before it is written: a record whose writing fails is in the store all the same.
        let wanted = to_be_held(record);
        match &wanted {
            Some(wanted) => self.met.insert(record.id.to_owned(), wanted.clone()),
            None => self.met.remove(record.id),
        };
        let handed = self.sweep.hand_in(record)?;
        match wanted {
            None => self.waiting.strike_off(record.id),
            Some(wanted) if handed == Handed::Written => self.waiting.add(wanted),
            // Whether it waits is worked out as the sweep ends, or is known from before.
            Some(_) => {}
        }
        Ok(handed)
    }

    /// Hands `relation` in and counts it as met.
    pub fn hand_in_relation(&mut self, relation: &VersionedRelation<'_>) -> Result<Handed, FillingError> {
        Ok(self.sweep.hand_in_relation(relation)?)
    }

    /// Ends the sweep: what it did not meet is taken out of the search index and then out of the vector
    /// index, a vector whose record has moved is held under its new project, and what is left of what it
    /// met waits for a vector.
    pub fn end(self) -> Result<Swept, FillingError> {
        let FillingSweep { sweep, vector_index, waiting, mut met } = self;
        let swept = sweep.end()?;
        waiting.strike_off_all_but(&met);
        let (mut gone, mut moved) = (Vec::new(), Vec::new());
        for held in vector_index.held()? {
            match met.get(&held.record) {
                None => gone.push(held.record),
                Some(wanted) if held == *wanted => {
                    met.remove(&held.record);
                }
                Some(wanted) if held.text_hash == wanted.text_hash => moved.push(wanted.clone()),
                Some(_) => {}
            }
        }
        // All of what waits is known now, and stands whichever of the writes below fails. What has moved
        // waits until its facts are written.
        waiting.set(met);
        for wanted in moved {
            vector_index.change_facts(&wanted.record, &wanted.project, wanted.kind)?;
            waiting.strike_off(&wanted.record);
        }
        if !gone.is_empty() {
            vector_index.take_out(&gone.iter().map(String::as_str).collect::<Vec<_>>())?;
        }
        // A crash after the last batch was written may have come before the index was made ready.
        vector_index.prepare()?;
        Ok(swept)
    }
}

/// What the vector index is to hold for `record`, and nothing for a deleted message.
fn to_be_held(record: &VersionedRecord<'_>) -> Option<VectorFacts> {
    (!record.is_a_deleted_message()).then(|| VectorFacts {
        record: record.id.to_owned(),
        text_hash: record.embedded_text().hash(),
        project: record.project.to_owned(),
        kind: record.fields.kind(),
    })
}

#[cfg(test)]
mod tests;
