//! The worker: one thread that alone reads the records and writes the two files.
//!
//! It does one step at a time, the first of those that are due, and sleeps when none is. What fails has a pause of
//! its own that keeps it from being tried at once again, so the loop never turns without either working or sleeping.

pub(super) mod bounds;
mod failing;
mod next_step;
pub(super) mod standing;
mod sweeping;

use super::failures::cut_short::CutShort;
use super::failures::pause::Pause;
use super::failures::retried::Retried;
use super::folder::Folder;
use super::handling::Handling;
use super::heard::listeners::Listeners;
use super::heard::searched::OwnQuery;
use super::reading::again::Tried;
use super::reading::lent::Lent;
use super::reading::reads::Reads;
use super::reading::{changed_since_it_was_level, Changed, ReadsRecords};
use super::stop::Stop;
use bounds::Bounds;
use fwd_core::search_contract::health::words_state::WordsLevel;
use fwd_search::keeping::filling::Filling;
use fwd_search::likeness::vector_table::VectorTable;
use next_step::Step;
use standing::{last_level_ms, of_table, AsOfAStep, Facts, Told, TABLE_NOT_OPEN_YET};
use std::collections::BTreeSet;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;
use std::time::{Duration, Instant};
use sweeping::WhySwept;

pub(super) struct Worker<R> {
    folder: Folder,
    reads: Arc<Lent<Reads<R>>>,
    handling: Handling<R>,
    stop: Arc<Stop>,
    listeners: Arc<Listeners>,
    told: Arc<Told>,
    drift_allowed: f64,
    /// The folder and the opening of the words.
    opening: Retried,
    /// Whatever is handed in, in a round or in a sweep.
    words: Retried,
    /// The look at the disk, which has failed from when one found too little room until one finds some again.
    room: Retried,
    /// The table of vectors while it is closed. An opening that succeeds does not end its failure, and a sweep does that
    /// has ended with no error of the table's.
    table: Retried,
    /// The queries of search's own, each by its place in [`OwnQuery::ALL`], until they are whole.
    queries: [Retried; OwnQuery::ALL.len()],
    longest_try: Duration,
    failed_ids: Pause,
    facts: Facts,
    last_level_ms: Option<i64>,
    /// What a sweep is due for, but for a set that passed its limit, which what is heard says by itself.
    sweep_due_for: BTreeSet<WhySwept>,
    /// This daemon did not hold the folder from before its standing queries opened on, so another process may have.
    /// That one wrote into the store meanwhile, and this daemon's node may never have heard of that.
    folder_was_held: bool,
    /// The last thing done was a round.
    round_was_last: bool,
    /// Something was written since it was last asked whether the words have drifted.
    asks_for_drift: bool,
    /// The log has it that nothing is taken out any more.
    doubt_is_said: bool,
}

impl<R: ReadsRecords> Worker<R> {
    /// The worker over `folder`, with everything to do that is done at a start. `handling` reads through `reads` too.
    pub(super) fn of(
        folder: Folder,
        reads: Arc<Lent<Reads<R>>>,
        handling: Handling<R>,
        stop: Arc<Stop>,
        listeners: Arc<Listeners>,
        told: Arc<Told>,
        bounds: Bounds,
    ) -> Worker<R> {
        let Bounds { opening, words, room, table, queries, longest_try, drift_allowed, .. } = bounds;
        let (shortest, longest) = bounds.failed_ids;
        let a_query_is_not_open = !reads.every_query_is_whole();
        Worker {
            folder_was_held: !folder.is_locked(),
            folder,
            reads,
            handling,
            stop,
            listeners,
            told,
            drift_allowed,
            opening: Retried::new("the opening of the search index", opening),
            words: Retried::new("keeping the search index", words),
            room: Retried::new("finding room for search", room),
            table: Retried::new("keeping the table of vectors", table),
            queries: OwnQuery::ALL.map(|of| Retried::new(reading_again(of), queries)),
            longest_try,
            failed_ids: Pause::between(shortest, longest),
            facts: Facts { a_query_is_not_open, ..Facts::default() },
            last_level_ms: None,
            sweep_due_for: BTreeSet::new(),
            round_was_last: false,
            asks_for_drift: false,
            doubt_is_said: false,
        }
    }

    /// Works until it is told to stop, or until it stops trying. The two files are closed then, and after them the
    /// folder's lock is let go.
    pub(super) fn run(mut self) {
        while !self.stop.is_set() && !self.facts.has_stopped_trying {
            self.turn();
            self.tell();
        }
    }

    /// One step, whatever comes of it.
    fn turn(&mut self) {
        let had_a_table = self.folder.has_an_open_table();
        let mut step = None;
        // What a panic leaves half told is let go: the filling with all it kept in memory is made anew from the two
        // files, of which SQLite takes back what no transaction had ended. What is kept beside it, what was heard,
        // what failed and what is due, is changed by steps that each leave it whole.
        let ended = catch_unwind(AssertUnwindSafe(|| {
            let next = self.next_step(Instant::now());
            step = Some(next);
            self.carry_out(next)
        }));
        if self.stop.is_set() {
            // Nothing that it meets as the daemon ends is a failure: the runtime may be gone in the midst of a read.
            return;
        }
        let now = Instant::now();
        match ended {
            Ok(Ok(())) => {}
            Ok(Err(why)) => self.was_cut_short(step == Some(Step::TakeOver), &why, now),
            Err(_) => self.panicked(step == Some(Step::TakeOver), now),
        }
        // The table's pause begins where the step closed it or tried it, and at no other while it is closed.
        if had_a_table || step == Some(Step::OpenTable) {
            if let Some(Err(why)) = self.folder.table() {
                self.table.failed(now, why);
            }
        }
        // Those that failed wait a pause before their first try too, and none runs where there are none.
        if !self.handling.failed().has_next() {
            self.failed_ids.succeeded();
        } else if self.failed_ids.ends().is_none() {
            self.failed_ids.failed(now);
        }
    }

    fn carry_out(&mut self, step: Step) -> Result<(), CutShort> {
        self.stop.goes_on()?;
        if matches!(step, Step::LookForRoom | Step::OpenTable | Step::Round | Step::Sweep | Step::TryFailed) {
            self.handling.room().is_left()?;
        }
        match step {
            Step::LookForRoom => {
                self.room.succeeded();
                if std::mem::take(&mut self.facts.has_no_room) {
                    self.facts.had_no_room_since_a_sweep = true;
                    self.sweep_due_for.insert(WhySwept::RoomAgain);
                }
                Ok(())
            }
            Step::ReadAgain(of) => self.reads.try_to_read_again(of, self.longest_try),
            Step::EndTry => self.end_try(),
            Step::TakeOver => self.take_over(),
            Step::OpenTable => {
                let is_tried_again = self.folder.table().is_some();
                self.folder.open_table()?;
                if is_tried_again && self.folder.has_an_open_table() {
                    // It lacks what was handed in while it was closed.
                    self.sweep_due_for.insert(WhySwept::TableOpened);
                }
                Ok(())
            }
            Step::Round => {
                self.round_was_last = false;
                let tally = self.handling.round(open(&mut self.folder))?;
                self.round_was_last = true;
                self.asks_for_drift |= tally.wrote();
                self.ask_for_drift()
            }
            Step::Sweep => {
                self.round_was_last = false;
                self.sweep()?;
                self.ask_for_drift()
            }
            Step::TryFailed => {
                self.round_was_last = false;
                let tally = self.handling.try_failed(open(&mut self.folder))?;
                match tally.recovered {
                    0 => self.failed_ids.failed(Instant::now()),
                    _ => self.failed_ids.succeeded(),
                }
                self.asks_for_drift |= tally.wrote();
                self.ask_for_drift()
            }
            Step::Sleep { for_ids, until } => {
                self.handling.heard().sleep(for_ids, until);
                Ok(())
            }
        }
    }

    /// Takes the end of the try that was under way.
    fn end_try(&mut self) -> Result<(), CutShort> {
        let Some(Tried { of, ended }) = self.reads.end_try(&self.listeners)? else { return Ok(()) };
        let retried = &mut self.queries[of as usize];
        match ended {
            Err(why) => retried.failed(Instant::now(), &why),
            Ok(()) => {
                retried.succeeded();
                self.facts.a_query_is_not_open = !self.reads.every_query_is_whole();
                self.facts.a_query_was_not_open_since_a_sweep = true;
                self.sweep_due_for.insert(WhySwept::QueryReadAgain);
            }
        }
        Ok(())
    }

    /// Takes the folder over and opens the words. This is done at the start, and again after a panic, under the folder's
    /// lock that is still held then.
    fn take_over(&mut self) -> Result<(), CutShort> {
        self.folder.take_over()?;
        if !self.facts.is_taken_over {
            self.facts.is_taken_over = true;
            // Asked only now that the listeners stand. A live query hears nothing of a record that is written while it
            // opens, so an answer from before would lack it for good.
            let Changed::Everything = changed_since_it_was_level();
            self.sweep_due_for.insert(WhySwept::Start);
        }
        self.facts.folder_is_held = false;
        self.facts.opening_failed = false;
        self.opening.succeeded();
        Ok(())
    }

    /// Tells how search stands now. What is heard tells of itself as somebody asks ([`Told::beside`]).
    fn tell(&mut self) {
        self.facts.view_is_in_doubt = self.view_is_in_doubt();
        if self.facts.words().0 == WordsLevel::Current {
            // The time first: what comes after it was not missing at it.
            let now_ms = fwd_core::now_ms();
            self.last_level_ms = Some(last_level_ms(self.handling.heard().waiting_since_ms(), now_ms));
            // While there is no room, what came since the last look waits for more than its round.
            self.facts.has_no_room = self.lacks_room() && self.words_wait(Instant::now());
        }
        self.told.tell(AsOfAStep {
            facts: self.facts,
            last_level_ms: self.last_level_ms,
            unreadable: self.handling.failed().len(),
            table: self.folder.table().map_or(TABLE_NOT_OPEN_YET, of_table),
        });
    }
}

/// The reading of the query `of` again, as the log names it.
fn reading_again(of: OwnQuery) -> &'static str {
    match of {
        OwnQuery::Scopes => "reading the standing query of scopes again",
        OwnQuery::Intentions => "reading the standing query of intentions again",
    }
}

/// The two files, for a step that is taken only while they are open.
fn open(folder: &mut Folder) -> &mut Filling<VectorTable> {
    folder.filling().expect("a step that hands records in is due only while the files are open")
}
