//! What was heard of changes and waits for the worker: ids alone, one set of them for each query whose records
//! are searched.
//!
//! A listener puts ids down inside the commit of whoever wrote. The worker takes ids out before it reads any of
//! their records, and holds no lock while it reads. So a change that comes while a record is handled puts its id
//! down again, and none is lost.

pub(super) mod in_order;
pub(super) mod listeners;
pub(super) mod searched;

use ankurah::changes::{ChangeSet, ItemChange};
use ankurah::signals::{Subscribe, SubscriptionGuard};
use ankurah::{EntityId, LiveQuery, View};
use fwd_core::project_graph::RecordViews;
use in_order::InOrder;
use searched::{SearchedId, SearchedQuery};
use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// What waits, under the one lock that the listeners, the worker and whoever wakes it take.
pub(super) struct Heard {
    waits: Mutex<Waits>,
    /// Told whenever something is put down, and whenever the worker is woken for another reason.
    comes: Condvar,
    /// How many ids a set holds at most.
    longest_set: usize,
}

#[derive(Default)]
struct Waits {
    /// The ids of each query, by its place in [`SearchedQuery::ALL`], in the order in which they came.
    ids: [InOrder<EntityId, ()>; SearchedQuery::ALL.len()],
    /// Whether a query lost rows, by its place too.
    lost_rows: [bool; SearchedQuery::ALL.len()],
    /// A set passed its limit and was emptied, and no sweep has begun since.
    sweep_owed: bool,
    /// The same, and no sweep that began since has ended. What the set held was told of and dropped, and nobody knows
    /// which records that were.
    lacks_what_was_dropped: bool,
    /// When the first of what waits came, and none while nothing waits.
    since_ms: Option<i64>,
    /// The worker is wanted for something other than ids.
    woken: bool,
}

impl Waits {
    fn hold_something(&self) -> bool {
        self.sweep_owed || self.ids.iter().any(|ids| !ids.is_empty())
    }

    /// Empties the set of `of` where it holds more than `longest`, and owes a sweep in its place.
    fn keep_within(&mut self, of: SearchedQuery, longest: usize) {
        let ids = &mut self.ids[of as usize];
        if ids.len() > longest {
            // TODO: owe what `changed_since_it_was_level` (`reading.rs`) names, and no sweep over everything, once it
            // answers with a list by Ankurah's digest tree. Nothing else can say which ids are dropped here.
            *ids = InOrder::default();
            self.sweep_owed = true;
            self.lacks_what_was_dropped = true;
        }
    }

    /// Something was taken out. When it was the last that waited, the next to come is the first again.
    fn forget_since_when_empty(&mut self) {
        if !self.hold_something() {
            self.since_ms = None;
        }
    }
}

impl Heard {
    pub(super) fn with_sets_of(longest_set: usize) -> Heard {
        Heard { waits: Mutex::default(), comes: Condvar::new(), longest_set }
    }

    /// The lock. Nothing that is done under it leaves what waits half changed, so one that a panic left behind is
    /// taken as it is: a listener must not fail the commit that it is called in.
    fn waits(&self) -> MutexGuard<'_, Waits> {
        self.waits.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Puts down what the query `of` told of at `at_ms`: the records that `changed`, and whether it lost rows. An
    /// id that waits already keeps its place.
    pub(super) fn hears(
        &self,
        of: SearchedQuery,
        changed: impl IntoIterator<Item = EntityId>,
        lost_rows: bool,
        at_ms: i64,
    ) {
        let mut waits = self.waits();
        for id in changed {
            waits.since_ms.get_or_insert(at_ms);
            if waits.ids[of as usize].get(&id).is_none() {
                waits.ids[of as usize].put_last(id, ());
                waits.keep_within(of, self.longest_set);
            }
        }
        if lost_rows {
            waits.lost_rows[of as usize] = true;
            waits.woken = true;
        }
        drop(waits);
        self.comes.notify_all();
    }

    /// Marks that the query `of` no longer holds every record it should. It stays so for as long as this lasts.
    pub(super) fn loses_rows(&self, of: SearchedQuery) {
        self.waits().lost_rows[of as usize] = true;
    }

    /// The queries that lost rows. What they hold is no longer all there is, so nothing may be taken for gone.
    pub(super) fn lost_rows(&self) -> Vec<SearchedQuery> {
        let lost_rows = self.waits().lost_rows;
        SearchedQuery::ALL.into_iter().filter(|of| lost_rows[*of as usize]).collect()
    }

    /// Takes out at most `at_most` ids, one from the head of each set in turn, so that a long set does not keep
    /// the others waiting.
    pub(super) fn take(&self, at_most: usize) -> Taken {
        let mut waits = self.waits();
        let since_ms = waits.since_ms;
        let mut ids = VecDeque::new();
        loop {
            let before = ids.len();
            for of in SearchedQuery::ALL {
                if ids.len() < at_most {
                    ids.extend(waits.ids[of as usize].take_first().map(|(id, ())| SearchedId { of, id }));
                }
            }
            if ids.len() == before {
                break;
            }
        }
        waits.forget_since_when_empty();
        Taken { ids, since_ms }
    }

    /// Puts what was taken and not handled before all that waits, in the order in which it was taken.
    pub(super) fn put_back(&self, taken: Taken) {
        let mut waits = self.waits();
        for SearchedId { of, id } in taken.ids.into_iter().rev() {
            waits.since_ms = [waits.since_ms, taken.since_ms].into_iter().flatten().min();
            waits.ids[of as usize].put_first(id, ());
            waits.keep_within(of, self.longest_set);
        }
    }

    /// Whether a sweep is owed for a set that passed its limit.
    pub(super) fn owes_a_sweep(&self) -> bool {
        self.waits().sweep_owed
    }

    /// The same, for whoever begins it. It is no longer owed then.
    pub(super) fn take_owed_sweep(&self) -> bool {
        let mut waits = self.waits();
        let owed = std::mem::take(&mut waits.sweep_owed);
        waits.forget_since_when_empty();
        owed
    }

    /// A sweep has gone over everything, and so over whatever was dropped before it began.
    pub(super) fn is_swept(&self) {
        let mut waits = self.waits();
        waits.lacks_what_was_dropped = waits.sweep_owed;
    }

    /// Whether changes were dropped with a set that passed its limit, and no sweep that began since has ended.
    pub(super) fn lacks_what_was_dropped(&self) -> bool {
        self.waits().lacks_what_was_dropped
    }

    /// Forgets all that waits, for when nobody takes it any more.
    pub(super) fn forget_what_waits(&self) {
        let mut waits = self.waits();
        waits.ids = Default::default();
        waits.sweep_owed = false;
        waits.since_ms = None;
    }

    /// How many ids wait.
    pub(super) fn len(&self) -> usize {
        self.waits().ids.iter().map(InOrder::len).sum()
    }

    /// When the first of what waits came, in milliseconds since 1970, and none when nothing waits.
    pub(super) fn waiting_since_ms(&self) -> Option<i64> {
        self.waits().since_ms
    }

    /// Wakes the worker, or has its next sleep end at once, for something other than ids.
    pub(super) fn wake(&self) {
        self.waits().woken = true;
        self.comes.notify_all();
    }

    /// Sleeps until the worker is woken, until `until`, or, `for_ids` too, until something waits. It looks under
    /// the lock before it sleeps, so nothing that came since the worker last looked is slept through.
    pub(super) fn sleep(&self, for_ids: bool, until: Option<Instant>) {
        let mut waits = self.waits();
        while !(waits.woken || for_ids && waits.hold_something()) {
            waits = match until.map(|until| until.saturating_duration_since(Instant::now())) {
                Some(Duration::ZERO) => break,
                Some(left) => self.comes.wait_timeout(waits, left).unwrap_or_else(PoisonError::into_inner).0,
                None => self.comes.wait(waits).unwrap_or_else(PoisonError::into_inner),
            };
        }
        waits.woken = false;
    }
}

/// What the worker took to handle, in the order in which it is handled. It holds an id until that is handled, so
/// that whatever ends the work in the midst leaves here what has to go back ([`Heard::put_back`]).
#[derive(Debug, Default)]
pub(super) struct Taken {
    ids: VecDeque<SearchedId>,
    /// When the first of what waited as this was taken had come.
    since_ms: Option<i64>,
}

impl Taken {
    /// The one to handle now.
    pub(super) fn first(&self) -> Option<SearchedId> {
        self.ids.front().copied()
    }

    /// The first was handled, or waits elsewhere.
    pub(super) fn first_is_done(&mut self) {
        self.ids.pop_front();
    }

    pub(super) fn ids(&self) -> impl Iterator<Item = &SearchedId> {
        self.ids.iter()
    }
}

/// Has `heard` hear of every change to a record of `query`, for as long as the guard lives: of a record that was
/// made, of one that came to match without being made then, and of every update, by which a relation is retracted
/// and a message deleted.
///
/// A record that is given as removed is not put down. Ankurah deletes none, and a node that is reset gives every
/// record as removed: what that says is that the query no longer holds all there is.
///
/// The query's first rows may be given too, after the wait for them has ended, since Ankurah marks a query as
/// initialized before it tells its listeners. They may so be handed in twice, which does no harm: the second time
/// nothing has changed.
pub(super) fn listen<R: RecordViews>(query: &LiveQuery<R>, of: SearchedQuery, heard: &Arc<Heard>) -> SubscriptionGuard {
    let heard = Arc::clone(heard);
    query.subscribe(move |told: ChangeSet<R>| {
        let changed = told.changes.iter().filter_map(|change| match change {
            ItemChange::Initial { item } | ItemChange::Add { item, .. } | ItemChange::Update { item, .. } => {
                Some(item.own().id())
            }
            ItemChange::Remove { .. } => None,
        });
        let lost_rows = told.changes.iter().any(|change| matches!(change, ItemChange::Remove { .. }));
        heard.hears(of, changed, lost_rows, fwd_core::now_ms());
    })
}

#[cfg(test)]
mod tests;
