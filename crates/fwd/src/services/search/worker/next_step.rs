//! What the worker does next: the first of what is due, in the order that stands here.

use super::Worker;
use crate::services::search::failures::pause::Pause;
use crate::services::search::folder::Awaits;
use crate::services::search::heard::searched::OwnQuery;
use crate::services::search::reading::ReadsRecords;
use fwd_core::search_contract::health::words_state::WordsLevel;
use std::time::Instant;

/// What the worker does next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    LookForRoom,
    ReadAgain(OwnQuery),
    EndTry,
    TakeOver,
    /// For the first time beside these words, or again where it is closed.
    OpenTable,
    Round,
    Sweep,
    TryFailed,
    /// Until it is woken, until then, or, where ids can be handled, until one comes.
    Sleep {
        for_ids: bool,
        until: Option<Instant>,
    },
}

impl<R: ReadsRecords> Worker<R> {
    /// The first of what is due at `now`.
    pub(super) fn next_step(&mut self, now: Instant) -> Step {
        // When the first of the pauses ends that alone keep something from being done.
        let mut until: Option<Instant> = None;
        let mut is_over = |pause: &Pause| {
            if !pause.is_over(now) {
                until = until.into_iter().chain(pause.ends()).min();
                return false;
            }
            true
        };
        let has_room = !self.lacks_room();
        if !has_room && is_over(self.room.pause()) {
            return Step::LookForRoom;
        }
        match self.reads.try_has_ended() {
            Some(true) => return Step::EndTry,
            Some(false) => {}
            None => {
                let can_be_tried =
                    |of: &OwnQuery| !self.reads.is_whole(*of) && is_over(self.queries[*of as usize].pause());
                if let Some(of) = OwnQuery::ALL.into_iter().find(can_be_tried) {
                    return Step::ReadAgain(of);
                }
            }
        }
        // Without room nothing is written but to take the folder over, which writes next to nothing.
        match self.folder.awaits() {
            Awaits::TakingOver if is_over(self.opening.pause()) => return Step::TakeOver,
            Awaits::TheTable if has_room && is_over(self.words.pause()) => return Step::OpenTable,
            Awaits::Records if has_room => {}
            // Words that are level are behind from the first that comes for them (`tell`), so that one wakes the worker.
            Awaits::Records => {
                let is_level = self.facts.words().0 == WordsLevel::Current;
                return Step::Sleep { for_ids: is_level, until };
            }
            _ => return Step::Sleep { for_ids: false, until },
        }
        if !self.folder.has_an_open_table() && is_over(self.table.pause()) {
            return Step::OpenTable;
        }
        if !is_over(self.words.pause()) {
            return Step::Sleep { for_ids: false, until };
        }
        let sweep_is_due = self.sweep_is_due();
        let failed_ids_are_due = self.handling.failed().has_next() && is_over(&self.failed_ids);
        // One round comes before a sweep or a batch of those that failed, and one only: a steady run of changes would
        // otherwise keep both from ever having their turn.
        let others_come_first = self.round_was_last && (sweep_is_due || failed_ids_are_due);
        if self.handling.heard().len() > 0 && !others_come_first {
            Step::Round
        } else if sweep_is_due {
            Step::Sweep
        } else if failed_ids_are_due {
            Step::TryFailed
        } else {
            Step::Sleep { for_ids: true, until }
        }
    }

    pub(super) fn sweep_is_due(&self) -> bool {
        !self.sweep_due_for.is_empty() || self.handling.heard().owes_a_sweep()
    }

    /// Whether something of the words is to be written at `now`.
    pub(super) fn words_wait(&self, now: Instant) -> bool {
        let failed_ids_wait = self.handling.failed().has_next() && self.failed_ids.is_over(now);
        self.handling.heard().len() > 0 || self.sweep_is_due() || failed_ids_wait
    }

    /// Whether the last look at the disk found too little room, or ended in a panic.
    pub(super) fn lacks_room(&self) -> bool {
        self.room.pause().ends().is_some()
    }
}
