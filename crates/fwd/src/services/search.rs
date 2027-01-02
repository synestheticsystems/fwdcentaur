//! Search's part in the daemon's services: what keeps the search index and the table of vectors level with
//! the store (`fwd_search::keeping::filling`), over the standing queries that it shares with routing.
//!
//! It hears of changes inside the commit of whoever writes, so a listener does no more than put an id down
//! (`heard`, `heard/listeners`). A worker on a thread of its own takes the ids from there (`worker`), and those of
//! records that could not be handled wait apart (`handling/failed_ids`). From an id it comes to the record through the
//! query that gave it (`reading`), and hands that in, a round of what was heard at a time or in a sweep over everything
//! (`handling`), to the two files in search's folder (`folder`).
//!
//! No failure of it reaches a writer, keeps the daemon from starting or ends it. What fails is tried again after a
//! pause that grows (`failures`, `worker/bounds`), and `/health` says how search stands meanwhile (`worker/standing`).
//! Search leaves room on the disk for the store, which stands there too (`folder/room`).
//! Whatever cuts the work short (`failures/cut_short`), nothing begins once the worker is told to stop (`stop`).
//! It is not waited for as the daemon ends: what it leaves of its files is what a kill leaves, and the next start mends
//! that. What would keep the store open is taken from it at the stop (`reading/lent`).

mod failures;
mod folder;
mod handling;
mod heard;
#[cfg(test)]
mod made_up;
mod reading;
mod stop;
mod worker;

use super::standing_queries::StandingQueries;
use folder::room::{FreeSpace, Room};
pub(crate) use folder::EarlyLock;
use folder::Folder;
use fwd_core::project::Paths;
use fwd_core::project_graph::NodeGraph;
use fwd_core::search_contract::health::search_health::SearchHealth;
use fwd_core::search_contract::modules::vector_index::MOST_BEFORE_PREPARING;
use fwd_search::Keeper;
use handling::Handling;
use heard::listeners::Listeners;
use heard::Heard;
use reading::lent::Lent;
use reading::reads::Reads;
use reading::{FromStandingQueries, ReadsRecords};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use stop::Stop;
use tokio::runtime::Handle;
use tracing::warn;
use worker::bounds::Bounds;
use worker::standing::Told;
use worker::Worker;

/// How many ids are handled in one go, before the worker looks at what else is due. The fewer, the sooner a
/// change is found that comes while many wait. What finds the nearest vectors compares a query with each vector
/// that is not in its graph yet, so what is written between two of its buildings is kept small too.
const IDS_IN_A_ROUND: usize = 64;

// The index is prepared after each round, which may have changed the vector of every id in it.
const _: () = assert!(IDS_IN_A_ROUND <= MOST_BEFORE_PREPARING);

/// How many ids of one standing query wait at most. More of them are no longer worth holding: a sweep, which
/// goes over everything, is owed in their place. They pile up only while nothing can be written, as with a full
/// disk, and that may last as long as the daemon runs.
const LONGEST_SET: usize = 20_000;

/// Search's part in the daemon's services. It hears from the start, and keeps the two files once it is told to
/// ([`Self::keep`]).
pub(crate) struct SearchKeeping {
    heard: Arc<Heard>,
    listeners: Arc<Listeners>,
    /// What the daemon has of the folder's lock, until the worker is given it.
    early_lock: Mutex<EarlyLock>,
    /// What the worker is to read through, until it is given that.
    reads: Mutex<Option<FromStandingQueries>>,
    /// Takes back what the worker was given to read through, once it was.
    takes_back: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    stop: Arc<Stop>,
    told: Arc<Told>,
}

impl SearchKeeping {
    /// Listens to `queries`, which were opened on the node `node` reads after `early_lock` was tried. What is heard
    /// waits until [`Self::keep`].
    pub(super) fn listening(node: NodeGraph, queries: &StandingQueries, early_lock: EarlyLock) -> SearchKeeping {
        let heard = Arc::new(Heard::with_sets_of(LONGEST_SET));
        SearchKeeping {
            listeners: Arc::new(Listeners::to(queries, &heard)),
            heard,
            early_lock: Mutex::new(early_lock),
            reads: Mutex::new(Some(FromStandingQueries::of(node, queries))),
            takes_back: Mutex::default(),
            stop: Arc::new(Stop::not_set()),
            told: Arc::new(Told::nothing_yet()),
        }
    }

    /// Starts to keep the files in the folder that `paths` names, for the daemon `keeper`, once. It is called on the
    /// daemon's runtime when the daemon listens, and returns before anything of it is done.
    pub(crate) fn keep(&self, paths: &Paths, keeper: Keeper) {
        let reads = self.reads.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(reads) = reads {
            let free = Box::new(|folder: &Path| fs4::available_space(folder));
            self.keep_within(Bounds::OF_THE_DAEMON, reads, free, paths, keeper);
        }
    }

    /// The same, by numbers, through what reads records and by what tells the free space that the caller gives.
    ///
    /// The thread is none of the runtime's. A worker of the runtime could not wait for a read, and as the daemon
    /// ends the runtime waits for every blocking call of its own, of which this would be one that goes on.
    fn keep_within(
        &self,
        bounds: Bounds,
        reads: impl ReadsRecords + 'static,
        free: FreeSpace,
        paths: &Paths,
        keeper: Keeper,
    ) {
        let room = Room::beside(paths.search_dir(), bounds.floor, free);
        let (runtime, heard) = (Handle::current(), Arc::clone(&self.heard));
        let reads = Arc::new(Lent::of(Reads::of(reads, runtime.clone(), Arc::clone(&heard))));
        let lent = Arc::clone(&reads);
        *self.takes_back.lock().unwrap_or_else(PoisonError::into_inner) = Some(Box::new(move || lent.take_back()));
        let stop = Arc::clone(&self.stop);
        let handling = Handling::of(Arc::clone(&reads), runtime, bounds.longest_read, room, stop, heard);
        let folder = Folder::of(paths, keeper, Arc::clone(&self.stop), self.take_early_lock());
        let (stop, listeners, told) = (Arc::clone(&self.stop), Arc::clone(&self.listeners), Arc::clone(&self.told));
        let worker = Worker::of(folder, reads, handling, stop, listeners, told, bounds);
        let started = std::thread::Builder::new().name("search".into()).spawn(move || worker.run());
        if let Err(why) = started {
            warn!("search has stopped until the daemon is started again: its thread could not be started: {why}");
            self.listeners.let_go();
            self.told.tell_that_it_stopped();
        }
    }

    fn take_early_lock(&self) -> EarlyLock {
        std::mem::take(&mut *self.early_lock.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// How search stands. It never waits for the worker.
    pub(crate) fn stands(&self) -> SearchHealth {
        self.told.beside(&self.heard)
    }

    /// Tells the worker to begin nothing more, and does not wait for it.
    ///
    /// When this has returned, search holds nothing of the node and nothing that keeps the store open, whatever the
    /// worker's thread is at and however it has ended: what it read through is taken back, and with it any row that it
    /// was reading, and no listener stands any more. A query that was being read again is cut off, and the runtime lets
    /// go of that at the latest as it ends.
    pub(crate) fn stop(&self) {
        self.stop.set();
        self.heard.wake();
        self.listeners.let_go();
        drop(self.take_early_lock());
        drop(self.reads.lock().unwrap_or_else(PoisonError::into_inner).take());
        let takes_back = self.takes_back.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(takes_back) = takes_back {
            takes_back();
        }
    }
}

impl Drop for SearchKeeping {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests;
