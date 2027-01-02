//! What the worker does where a step did not come to its end.

use super::{WhySwept, Worker};
use crate::services::search::failures::cut_short::CutShort;
use crate::services::search::heard::searched::SearchedId;
use crate::services::search::reading::ReadsRecords;
use std::time::Instant;
use tracing::warn;

impl<R: ReadsRecords> Worker<R> {
    /// A step ended before it had done all, by an error that is none of one record's own.
    pub(super) fn was_cut_short(&mut self, as_it_took_over: bool, why: &CutShort, now: Instant) {
        // Before anything is let go for good, or it would wait for nobody.
        self.handling.put_back_what_is_left();
        if why.is_for_good() {
            warn!("search has stopped until the daemon is started again: {why}");
            self.facts.has_stopped_trying = true;
            // Or the table would be told as open for good.
            self.folder.close_files();
            // Nobody takes what they would put down, nor what a query that is being read again would.
            self.listeners.let_go();
            self.reads.take_back();
        } else if matches!(why, CutShort::NoRoom { .. }) {
            // Words that are level stay so on a full disk. They are behind once something of theirs waits for room.
            self.facts.has_no_room = self.words_wait(now);
            self.room.failed(now, why);
        } else if as_it_took_over {
            self.facts.folder_is_held = why.is_held_by_another();
            self.facts.opening_failed = !self.facts.folder_is_held;
            self.folder_was_held |= self.facts.folder_is_held;
            self.opening.failed(now, why);
        } else {
            self.words_failed();
            self.words.failed(now, why);
        }
    }

    pub(super) fn panicked(&mut self, as_it_took_over: bool, now: Instant) {
        // Its message is not quoted, since it may hold what a record says.
        let why = match self.handling.panicked() {
            Some(SearchedId { of, id }) => format!("it panicked over {}, one of the {of}", id.to_base64()),
            None => "it panicked".to_owned(),
        };
        self.handling.put_back_what_is_left();
        self.folder.close_files();
        self.words_failed();
        if self.handling.room().has_panicked() {
            self.room.failed(now, &why);
        } else if as_it_took_over {
            self.facts.folder_is_held = false;
            self.facts.opening_failed = true;
            self.opening.failed(now, &why);
        } else {
            self.words.failed(now, &why);
        }
    }

    fn words_failed(&mut self) {
        self.facts.failed_since_a_sweep = true;
        self.sweep_due_for.insert(WhySwept::Failure);
    }
}
