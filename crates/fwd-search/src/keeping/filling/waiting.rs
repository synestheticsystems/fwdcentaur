//! What waits for a vector, and whose turn it is.

use fwd_core::search_contract::modules::vector_index::VectorFacts;
use std::collections::{BTreeMap, BTreeSet};

/// The records that wait for a vector, by id.
#[derive(Default)]
pub(super) struct Waiting {
    records: BTreeMap<String, Waits>,
    /// Whether a sweep has said what waits. Until then only what was handed in since is among the records.
    is_known: bool,
}

struct Waits {
    /// What the vector index is to hold for the record.
    wanted: VectorFacts,
    /// How often the record was given out with the text it has.
    turns: u32,
}

impl Waiting {
    /// How many records wait, and none while no one knows.
    pub(super) fn count(&self) -> Option<usize> {
        self.is_known.then_some(self.records.len())
    }

    /// The ids of the `at_most` that had the fewest turns, which have had one more then. Equals stand in
    /// the order of their ids.
    pub(super) fn next(&mut self, at_most: usize) -> Vec<String> {
        let mut in_turn: Vec<(&String, &mut Waits)> = self.records.iter_mut().collect();
        in_turn.sort_by_key(|(_, waits)| waits.turns);
        in_turn.truncate(at_most);
        let given_out = in_turn.into_iter().map(|(record, waits)| {
            waits.turns += 1;
            record.clone()
        });
        given_out.collect()
    }

    /// What the vector index is to hold for `record`, and none for one that does not wait.
    pub(super) fn wanted(&self, record: &str) -> Option<&VectorFacts> {
        self.records.get(record).map(|waits| &waits.wanted)
    }

    /// Has the record of `wanted` wait for the vector of that text, and no longer for another. The turns it
    /// had with the same text it has had.
    pub(super) fn add(&mut self, wanted: VectorFacts) {
        let before = self.records.get(&wanted.record).filter(|waits| waits.wanted.text_hash == wanted.text_hash);
        let turns = before.map_or(0, |waits| waits.turns);
        self.records.insert(wanted.record.clone(), Waits { wanted, turns });
    }

    pub(super) fn strike_off(&mut self, record: &str) {
        self.records.remove(record);
    }

    /// Strikes off every record that `may_wait` does not hold for.
    pub(super) fn strike_off_all_but(&mut self, may_wait: impl Fn(&str) -> bool) {
        self.records.retain(|record, _| may_wait(record));
    }

    /// Has the records of `wanted` wait, and those of `not_read` that wait already. No others do.
    pub(super) fn set(&mut self, wanted: BTreeMap<String, VectorFacts>, not_read: &BTreeSet<String>) {
        self.strike_off_all_but(|record| wanted.contains_key(record) || not_read.contains(record));
        wanted.into_values().for_each(|wanted| self.add(wanted));
        self.is_known = true;
    }
}
