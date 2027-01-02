//! The worker's sweeps: what each is run for, what one that ended makes good, and when the words have drifted so far that
//! another is due.

use super::{open, Worker};
use crate::services::search::failures::cut_short::CutShort;
use crate::services::search::handling::Ending;
use crate::services::search::reading::ReadsRecords;
use std::fmt;
use tracing::{info, warn};

/// What a sweep is run for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum WhySwept {
    Start,
    Failure,
    RoomAgain,
    QueryReadAgain,
    TableOpened,
    TooMuchHeard,
    Drift,
}

impl fmt::Display for WhySwept {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            WhySwept::Start => "the start",
            WhySwept::Failure => "a failure",
            WhySwept::RoomAgain => "room on the disk again",
            WhySwept::QueryReadAgain => "a standing query that is whole by now",
            WhySwept::TableOpened => "a table of vectors that is open again",
            WhySwept::TooMuchHeard => "more changes than are kept one by one",
            WhySwept::Drift => "words that have drifted",
        })
    }
}

impl<R: ReadsRecords> Worker<R> {
    pub(super) fn sweep(&mut self) -> Result<(), CutShort> {
        // Taken as it begins, so that what a sweep falls due for while this one runs has another one after it.
        let mut due_for = std::mem::take(&mut self.sweep_due_for);
        if self.handling.take_owed_sweep() {
            due_for.insert(WhySwept::TooMuchHeard);
        }
        let causes = due_for.iter().map(WhySwept::to_string).collect::<Vec<_>>().join(", ");
        info!("search goes over the store, for {causes}");
        let walked = match self.handling.sweep(open(&mut self.folder), self.drift_allowed, !self.folder_was_held) {
            Ok(walked) => walked,
            Err(why) => {
                self.sweep_due_for.append(&mut due_for);
                return Err(why);
            }
        };
        self.words.succeeded();
        self.facts.failed_since_a_sweep = false;
        self.asks_for_drift = true;

        let tally = walked.tally;
        let written = format!(
            "{} records and {} relations written, {} could not be taken in",
            tally.records_written, tally.relations_written, tally.failed
        );
        let ending = walked.ending;
        if ending == Ending::Dropped {
            info!("search went over what it can see of the store, for {causes}: {written}, {ending}");
        } else {
            self.facts.has_swept = true;
            self.facts.had_no_room_since_a_sweep = false;
            self.facts.a_query_was_not_open_since_a_sweep = false;
            self.handling.heard().is_swept();
            info!("search went over the whole store, for {causes}: {written}, {ending}");
            if self.folder.has_an_open_table() {
                self.table.succeeded();
            }
        }
        if self.view_is_in_doubt() && !self.doubt_is_said {
            self.doubt_is_said = true;
            warn!("search cannot be sure that it sees every record, so it takes none out until the daemon is started again");
        }
        Ok(())
    }

    /// Has a sweep due where the words have drifted too far. While something is known that would keep the sweep from
    /// filling them again, it is not asked, since one sweep would follow the other for ever, and it is asked once
    /// that is gone. A record that failed would, whose words are in the file alone, and a relation has none.
    pub(super) fn ask_for_drift(&mut self) -> Result<(), CutShort> {
        let can_be_made_good =
            !self.handling.failed().have_a_record() && self.handling.sees_every_record() && !self.folder_was_held;
        if self.asks_for_drift && can_be_made_good {
            self.stop.goes_on()?;
            if open(&mut self.folder).words_have_drifted(self.drift_allowed)? {
                self.sweep_due_for.insert(WhySwept::Drift);
            }
            self.asks_for_drift = false;
        }
        Ok(())
    }

    pub(super) fn view_is_in_doubt(&self) -> bool {
        self.folder_was_held || !self.handling.heard().lost_rows().is_empty()
    }
}
