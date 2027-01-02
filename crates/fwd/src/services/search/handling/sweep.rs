//! A sweep over everything that the standing queries hold, through the crate's own (`fwd_search::keeping::filling`).

use super::{without_a_failed_table, CutShort, Handling, Tally};
use crate::services::search::heard::searched::{SearchedId, SearchedQuery};
use crate::services::search::reading::ReadsRecords;
use crate::services::search::IDS_IN_A_ROUND;
use fwd_search::keeping::filling::Filling;
use fwd_search::keeping::search_index::handed_in::sweep::Swept;
use fwd_search::likeness::vector_table::VectorTable;
use std::fmt;

/// What came of a sweep that went over everything the queries hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::services::search) struct Walked {
    pub(in crate::services::search) tally: Tally,
    pub(in crate::services::search) ending: Ending,
}

/// What became of a sweep at its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::services::search) enum Ending {
    /// Nothing may be taken for gone, so it was dropped.
    Dropped,
    /// What was gone was taken out.
    TookOut(Swept),
    /// What was gone was taken out of the words, and then the table of vectors failed. Its error does not say how much
    /// that was.
    TookOutUncounted,
}

impl fmt::Display for Ending {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Ending::Dropped => f.write_str("nothing taken out"),
            Ending::TookOut(Swept { records, relations }) => {
                write!(f, "{records} records and {relations} relations taken out")
            }
            Ending::TookOutUncounted => f.write_str("what was gone taken out of the words alone"),
        }
    }
}

impl<R: ReadsRecords> Handling<R> {
    /// Hands in everything that the queries hold, and what changes meanwhile, and then takes out what is held and
    /// was not met.
    ///
    /// Nothing is taken out where a query does not hold every record, or where `may_take_out` says that for a reason
    /// of the caller's. Such a sweep is walked all the same, so that a search finds what can be read, and is dropped
    /// at its end. Whether it may is settled as it begins, and can only turn to no after that: a query that comes to
    /// hold its rows meanwhile was not walked whole.
    ///
    /// The room on the disk is looked at after each part that was handed in, and so right before the end too.
    pub(in crate::services::search) fn sweep(
        &mut self,
        filling: &mut Filling<VectorTable>,
        drift_allowed: f64,
        may_take_out: bool,
    ) -> Result<Walked, CutShort> {
        let may_take_out = may_take_out && self.sees_every_record();
        let mut tally = Tally::default();
        self.stop.goes_on()?;
        let mut sweep = filling.sweep(drift_allowed)?;
        // TODO: go over the records that `changed_since_it_was_level` (`reading.rs`) names, once it answers with a list
        // by Ankurah's digest tree. Every record is gone over here, since nothing says which have changed. That stays
        // for what no such list names, as the words that are filled again from every text.
        for of in SearchedQuery::ALL {
            let ids = match self.reads.with(|reads| reads.rows.all(of))? {
                Ok(ids) => ids,
                // Nothing is taken out by this sweep whatever this query lacks, so the others are walked without it. A
                // node that was reset leaves a query that had no rows without them and with nothing removed.
                Err(_) if !(may_take_out && self.sees_every_record()) => continue,
                Err(not_held) => return Err(not_held.into()),
            };
            for part in ids.chunks(IDS_IN_A_ROUND) {
                for id in part {
                    self.handle(SearchedId { of, id: *id }, &mut sweep, &mut tally)?;
                }
                // No more than a round's of what came meanwhile, or a steady run of changes would keep the walk from
                // its end.
                self.take(IDS_IN_A_ROUND);
                self.handle_what_was_taken(&mut sweep, &mut tally)?;
                self.room.is_left()?;
            }
        }
        // As many as wait now. What comes after them waits for its round.
        let mut waiting = self.heard.len();
        while waiting > 0 {
            waiting -= match self.take(waiting.min(IDS_IN_A_ROUND)) {
                0 => break,
                took => took,
            };
            self.handle_what_was_taken(&mut sweep, &mut tally)?;
            self.room.is_left()?;
        }
        self.stop.goes_on()?;
        // Looked at again right before the end, since a query may have lost its rows as it was walked.
        if !(may_take_out && self.sees_every_record()) {
            return Ok(Walked { tally, ending: Ending::Dropped });
        }
        let ended = sweep.end();
        let ending = without_a_failed_table(filling, ended)?.map_or(Ending::TookOutUncounted, Ending::TookOut);
        Ok(Walked { tally, ending })
    }
}
