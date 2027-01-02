//! The records and relations that could not be handled, each for itself, and so are tried again later.
//!
//! They wait apart from what is heard. Put back there, 64 of them would come first in every round and hold up
//! every other change, or, put behind all others, would never have a turn while changes keep coming.

use crate::services::search::heard::in_order::InOrder;
use crate::services::search::heard::searched::{SearchedId, SearchedQuery};
use crate::services::search::heard::Taken;
use std::collections::HashSet;

/// Why a record or a relation could not be handled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::services::search) enum WhyFailed {
    /// It could not be read.
    NotRead,
    /// The search index refused it, and nothing else.
    Refused,
    /// Handling it stopped the worker: it panicked, or its read did not come back in time.
    StoppedTheWorker,
}

/// The ids whose handling failed: what the search index does not hold as it is now. It is of the worker alone, and
/// needs no limit, since it holds only what was tried, each once, and a sweep in its place would fill it again.
#[derive(Debug, Default)]
pub(in crate::services::search) struct FailedIds {
    /// In the order in which they are tried again.
    again: InOrder<SearchedId, WhyFailed>,
    /// Those that stopped the worker twice. They are tried no more until they change or may have
    /// ([`Self::forget_given_up`]), or one record would stop every sweep at the same place for ever.
    given_up: HashSet<SearchedId>,
}

impl FailedIds {
    /// The handling of `id` failed. It goes behind the others, so that each has its turn. One that was given up
    /// stays so. Says whether this is news: it had not failed before, or not for this.
    pub(in crate::services::search) fn add(&mut self, id: SearchedId, why: WhyFailed) -> bool {
        if self.is_given_up(&id) {
            return false;
        }
        let before = self.again.strike_off(&id);
        if before == Some(WhyFailed::StoppedTheWorker) && why == WhyFailed::StoppedTheWorker {
            self.given_up.insert(id);
        } else {
            self.again.put_last(id, why);
        }
        before != Some(why)
    }

    /// Strikes `id` off, which was handled well, and says whether it stood here.
    pub(in crate::services::search) fn strike_off(&mut self, id: &SearchedId) -> bool {
        self.given_up.remove(id) | self.again.strike_off(id).is_some()
    }

    /// Strikes off what changed since it failed and was `taken` with the others, one that was given up among it.
    pub(in crate::services::search) fn strike_off_changed(&mut self, taken: &Taken) {
        for id in taken.ids() {
            self.strike_off(id);
        }
    }

    /// Forgets which were given up, once changes were dropped of which nobody knows: any of them may have changed. What
    /// one did before counts no more, as after a change that was heard.
    pub(in crate::services::search) fn forget_given_up(&mut self) {
        self.given_up.clear();
    }

    /// Those whose turn it is, at most `at_most`. They stand here until they are handled well or fail again.
    pub(in crate::services::search) fn next(&self, at_most: usize) -> Vec<SearchedId> {
        self.again.keys().take(at_most).collect()
    }

    /// Whether one of them is to be tried again.
    pub(in crate::services::search) fn has_next(&self) -> bool {
        !self.again.is_empty()
    }

    /// Whether `id` is not to be read, since it stopped the worker twice and has not changed since.
    pub(in crate::services::search) fn is_given_up(&self, id: &SearchedId) -> bool {
        self.given_up.contains(id)
    }

    /// Whether a record is among them, those that were given up too, and not relations alone.
    pub(in crate::services::search) fn have_a_record(&self) -> bool {
        self.again.keys().chain(self.given_up.iter().copied()).any(|id| id.of != SearchedQuery::Relations)
    }

    /// How many there are, those that were given up among them.
    pub(in crate::services::search) fn len(&self) -> usize {
        self.again.len() + self.given_up.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::search::heard::Heard;
    use ankurah::EntityId;

    fn tasks<const N: usize>() -> [SearchedId; N] {
        std::array::from_fn(|_| SearchedId { of: SearchedQuery::Tasks, id: EntityId::random() })
    }

    #[test]
    fn a_failed_id_that_fails_again_has_its_next_turn_after_the_others() {
        let [a, b, c] = tasks();
        let mut failed = FailedIds::default();
        for id in [a, b, c] {
            assert!(failed.add(id, WhyFailed::NotRead), "it is news");
        }
        assert_eq!(failed.next(2), [a, b]);
        assert_eq!(failed.next(2), [a, b], "a turn that was cut off is had again");
        assert!(failed.add(a, WhyFailed::Refused), "it failed for something else");
        assert!(!failed.add(a, WhyFailed::Refused));
        assert!(failed.strike_off(&b), "it stood here");
        assert!(!failed.strike_off(&b));
        assert_eq!((failed.next(64), failed.len()), (vec![c, a], 2));
    }

    #[test]
    fn one_that_stops_the_worker_twice_is_given_up_and_still_counted_until_it_changes() {
        let [stops, read] = tasks();
        let mut failed = FailedIds::default();
        failed.add(stops, WhyFailed::StoppedTheWorker);
        failed.add(read, WhyFailed::NotRead);
        assert!(!failed.is_given_up(&stops), "it has one more turn");
        assert_eq!(failed.next(64), [stops, read]);

        failed.add(stops, WhyFailed::StoppedTheWorker);
        failed.add(read, WhyFailed::StoppedTheWorker);
        assert_eq!([stops, read].map(|id| failed.is_given_up(&id)), [true, false]);
        failed.add(stops, WhyFailed::NotRead);
        assert_eq!((failed.next(64), failed.len()), (vec![read], 2));

        assert!(failed.strike_off(&stops));
        assert!(!failed.is_given_up(&stops));
        failed.add(stops, WhyFailed::StoppedTheWorker);
        assert!(!failed.is_given_up(&stops), "what it did before it changed no longer counts");

        failed.add(stops, WhyFailed::StoppedTheWorker);
        failed.forget_given_up();
        assert!(!failed.is_given_up(&stops));
        assert_eq!((failed.next(64), failed.len()), (vec![read], 1), "one that was not given up stands");
    }

    #[test]
    fn a_record_among_them_is_told_from_relations_alone_also_where_it_was_given_up() {
        let [task] = tasks();
        let relation = SearchedId { of: SearchedQuery::Relations, id: EntityId::random() };
        let mut failed = FailedIds::default();
        for id in [relation, relation] {
            failed.add(id, WhyFailed::StoppedTheWorker);
            assert!(!failed.have_a_record());
        }
        for _ in 0..2 {
            failed.add(task, WhyFailed::StoppedTheWorker);
            assert!(failed.have_a_record());
        }
        failed.strike_off(&task);
        assert!(!failed.have_a_record() && failed.len() == 1);
    }

    #[test]
    fn a_new_change_strikes_a_failed_id_off_so_that_it_is_tried_with_the_others() {
        let [changed, unchanged, given_up] = tasks();
        let mut failed = FailedIds::default();
        for id in [changed, unchanged, given_up, given_up] {
            failed.add(id, WhyFailed::StoppedTheWorker);
        }
        let heard = Heard::with_sets_of(8);
        heard.hears(SearchedQuery::Tasks, [changed.id, given_up.id], false, 1);
        failed.strike_off_changed(&heard.take(64));
        assert_eq!((failed.next(64), failed.len()), (vec![unchanged], 1));
        assert!(!failed.is_given_up(&given_up));
    }
}
