//! The numbers that the worker goes by.

use fwd_search::keeping::search_index::handed_in::sweep::DRIFT_ALLOWED;
use std::time::Duration;

/// How long the worker pauses after a failure, the shortest and the longest, how long it waits for a read, how much of
/// the disk it leaves free, and how far the words may drift.
///
/// A longest pause is at least twenty times what one try takes on a large store, so that what fails for good is tried
/// again at next to no cost. How much longer it is follows from who waits for it.
pub(in crate::services::search) struct Bounds {
    /// Before the folder and the file of words are tried again. A try takes no time to speak of, and a second daemon
    /// over one folder waits this long at most once the first has ended, so the longest is short.
    pub(in crate::services::search) opening: (Duration, Duration),
    /// Before anything is handed in again after a failure of the words. A sweep follows each, and where it has to write
    /// every record while others write too, it takes by far the longest of all that is tried.
    pub(in crate::services::search) words: (Duration, Duration),
    /// Before those that failed for themselves alone are tried again. A try is quick, but a record that stays as it is
    /// seldom does better at the next.
    pub(in crate::services::search) failed_ids: (Duration, Duration),
    /// Before a table of vectors that is closed is tried again. An opening checks the whole file, and a sweep follows
    /// one that succeeds. The words go on meanwhile, so nobody waits for it in haste.
    pub(in crate::services::search) table: (Duration, Duration),
    /// Before the disk is looked at again that had too little room. A look takes no time, and whoever made room waits
    /// this long at most.
    pub(in crate::services::search) room: (Duration, Duration),
    /// Before a query of search's own that is not whole is read again. A try ends with [`Self::longest_try`] at the
    /// latest.
    pub(in crate::services::search) queries: (Duration, Duration),
    /// How long one try to read such a query is waited for.
    pub(in crate::services::search) longest_try: Duration,
    /// How many bytes of the disk stay free of what search writes.
    pub(in crate::services::search) floor: u64,
    /// How long the reading of one record is waited for.
    pub(in crate::services::search) longest_read: Duration,
    /// The share of the records held of which the words may be rewritten before a sweep fills them again. For fewer
    /// rows than `LEAST_DRIFT` none does, whatever share they are.
    pub(in crate::services::search) drift_allowed: f64,
}

/// 1 GiB. Search shares the disk with the store, whose writes must not fail because search filled it. The words, the
/// table of vectors, their logs, and a copy of the table that is carried over to a new layout fit well inside it.
///
/// It is a precaution and no promise. The room is looked at between writes and is not held, so others may take it
/// meanwhile. That is why the floor stands far above what is written between two looks.
const FLOOR: u64 = 1 << 30;

impl Bounds {
    pub(in crate::services::search) const OF_THE_DAEMON: Bounds = Bounds {
        opening: (Duration::from_secs(1), Duration::from_secs(15)),
        words: (Duration::from_secs(1), Duration::from_secs(10 * 60)),
        failed_ids: (Duration::from_secs(5), Duration::from_secs(10 * 60)),
        table: (Duration::from_secs(5), Duration::from_secs(10 * 60)),
        room: (Duration::from_secs(1), Duration::from_secs(2 * 60)),
        queries: (Duration::from_secs(1), Duration::from_secs(10 * 60)),
        longest_try: Duration::from_secs(30),
        floor: FLOOR,
        // A record's fields come from memory, so this only detects a read that never ends.
        longest_read: Duration::from_secs(10),
        drift_allowed: DRIFT_ALLOWED,
    };
}
