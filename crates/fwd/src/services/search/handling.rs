//! From an id to the two indexes: its record is read through the query that gave it, and handed in.
//!
//! A round does this with what was heard, and a sweep with everything that the queries hold (`handling/sweep.rs`).
//! What fails for one record alone is put with the ids that failed, and the rest goes on. A table of vectors that fails
//! is closed, and the words go on without it. Anything else cuts the work short, and what was taken and not handled is
//! still here, for whoever called to put back.

pub(super) mod failed_ids;
mod sweep;

pub(super) use sweep::Ending;

use super::failures::cut_short::CutShort;
use super::folder::room::Room;
use super::heard::searched::{SearchedId, SearchedQuery};
use super::heard::{Heard, Taken};
use super::reading::lent::Lent;
use super::reading::reads::Reads;
use super::reading::{HandedIn, ReadsRecords};
use super::stop::Stop;
use super::IDS_IN_A_ROUND;
use failed_ids::{FailedIds, WhyFailed};
use fwd_core::search_contract::modules::vector_index::{FillVectorIndex, VectorIndexError};
use fwd_search::keeping::filling::{Filling, FillingError, FillingSweep};
use fwd_search::keeping::search_index::handed_in::record::VersionedRecord;
use fwd_search::keeping::search_index::handed_in::relation::VersionedRelation;
use fwd_search::keeping::search_index::handed_in::Handed;
use fwd_search::keeping::search_index::FailedFor;
use fwd_search::likeness::vector_table::VectorTable;
use std::fmt::Display;
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;
use tokio::runtime::Handle;
use tracing::{debug, warn};

/// What the worker handles ids with, and what it knows of them.
pub(super) struct Handling<R> {
    reads: Arc<Lent<Reads<R>>>,
    /// The runtime on which a read is waited for. The worker's thread is none of the runtime's, which could not wait.
    runtime: Handle,
    /// How long one read is waited for.
    longest_read: Duration,
    /// The disk that what is handed in is written to.
    room: Room,
    stop: Arc<Stop>,
    heard: Arc<Heard>,
    failed: FailedIds,
    /// What was taken out of what was heard and is not handled yet. It is kept here and not by the work itself, so
    /// that it is still there when the work is cut short, by a panic too.
    taken: Taken,
    /// The id that is handled now, and none between two. Whatever else ends in a panic has none in hand.
    in_hand: Option<SearchedId>,
}

/// What came of the ids that were handled.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Tally {
    pub(super) records_written: usize,
    pub(super) relations_written: usize,
    /// Those that failed for themselves alone, and those that are not read any more because they stopped the worker.
    pub(super) failed: usize,
    /// Those that had failed before and were handled well now.
    pub(super) recovered: usize,
}

/// Where a record or a relation is handed in: the two indexes themselves, or a sweep of them. An error is of the words
/// alone.
trait TakesIn {
    fn record(&mut self, record: &VersionedRecord<'_>) -> Result<Handed, FillingError>;
    fn relation(&mut self, relation: &VersionedRelation<'_>) -> Result<Handed, FillingError>;
    /// `id` is in the store, and was not read.
    fn passes_over(&mut self, id: SearchedId);
}

impl TakesIn for Filling<VectorTable> {
    fn record(&mut self, record: &VersionedRecord<'_>) -> Result<Handed, FillingError> {
        let handed = self.hand_in(record);
        // Where the table failed, nobody says whether the words were written or stood already. It is taken that they
        // were, so that it is asked whether they have drifted.
        Ok(without_a_failed_table(self, handed)?.unwrap_or(Handed::Written))
    }

    fn relation(&mut self, relation: &VersionedRelation<'_>) -> Result<Handed, FillingError> {
        self.hand_in_relation(relation)
    }

    /// What is held of it stands. A sweep alone takes out what it was not told of.
    fn passes_over(&mut self, _id: SearchedId) {}
}

/// The table is written as the sweep ends and not before, so nothing that is handed in here gives an error of its.
impl TakesIn for FillingSweep<'_, VectorTable> {
    fn record(&mut self, record: &VersionedRecord<'_>) -> Result<Handed, FillingError> {
        self.hand_in(record)
    }

    fn relation(&mut self, relation: &VersionedRelation<'_>) -> Result<Handed, FillingError> {
        self.hand_in_relation(relation)
    }

    fn passes_over(&mut self, SearchedId { of, id }: SearchedId) {
        match of {
            SearchedQuery::Relations => self.relation_could_not_be_read(&id.to_base64()),
            SearchedQuery::Messages
            | SearchedQuery::Tasks
            | SearchedQuery::Decisions
            | SearchedQuery::Scopes
            | SearchedQuery::Intentions => self.could_not_be_read(&id.to_base64()),
        }
    }
}

/// What `done` gave, and none where the table of vectors failed in it. The words are written before the table, always, so
/// that they have what was to be done then. The table is closed, and takes what comes without doing it. Once it is opened
/// again it lacks that, and a sweep brings it level.
fn without_a_failed_table<T>(
    filling: &mut Filling<VectorTable>,
    done: Result<T, FillingError>,
) -> Result<Option<T>, FillingError> {
    let why = match done {
        Ok(done) => return Ok(Some(done)),
        Err(failed @ FillingError::SearchIndex(_)) => return Err(failed),
        Err(FillingError::VectorIndex(why)) => why,
        // Neither comes, since nothing is embedded here. Both would be met after the words.
        Err(failed @ (FillingError::Embedding(_) | FillingError::AnotherModels { .. })) => {
            VectorIndexError::failed(failed.to_string(), failed)
        }
    };
    filling.vector_index_mut().close(why);
    Ok(None)
}

impl<R: ReadsRecords> Handling<R> {
    /// Handles what `heard` holds, reading through `reads`, each record for no longer than `longest_read`, until
    /// `stop` is set. A sweep goes on for as long as there is `room`. Before anything else whoever calls looks
    /// ([`Self::room`]).
    pub(super) fn of(
        reads: Arc<Lent<Reads<R>>>,
        runtime: Handle,
        longest_read: Duration,
        room: Room,
        stop: Arc<Stop>,
        heard: Arc<Heard>,
    ) -> Handling<R> {
        let (failed, taken) = (FailedIds::default(), Taken::default());
        Handling { reads, runtime, longest_read, room, stop, heard, failed, taken, in_hand: None }
    }

    /// Handles what was heard first, and no more of it than a round takes.
    pub(super) fn round(&mut self, filling: &mut Filling<VectorTable>) -> Result<Tally, CutShort> {
        let mut tally = Tally::default();
        self.take(IDS_IN_A_ROUND);
        self.handle_what_was_taken(filling, &mut tally)?;
        self.prepare(filling)?;
        Ok(tally)
    }

    /// Tries those that failed and whose turn it is, and no more of them than a round takes.
    pub(super) fn try_failed(&mut self, filling: &mut Filling<VectorTable>) -> Result<Tally, CutShort> {
        let mut tally = Tally::default();
        for id in self.failed.next(IDS_IN_A_ROUND) {
            self.handle(id, filling, &mut tally)?;
        }
        self.prepare(filling)?;
        Ok(tally)
    }

    /// Puts what was taken and not handled back where it waited, however the work ended.
    pub(super) fn put_back_what_is_left(&mut self) {
        self.heard.put_back(std::mem::take(&mut self.taken));
    }

    /// The work ended in a panic. Gives the id that was in hand, if one was.
    pub(super) fn panicked(&mut self) -> Option<SearchedId> {
        let id = self.in_hand.take()?;
        self.stopped_the_worker(id);
        Some(id)
    }

    /// Handling `id` cut the work short. It is put with those that failed, and does not go back to where it waited.
    fn stopped_the_worker(&mut self, id: SearchedId) {
        if self.taken.first() == Some(id) {
            self.taken.first_is_done();
        }
        self.failed.add(id, WhyFailed::StoppedTheWorker);
        if self.failed.is_given_up(&id) {
            let SearchedId { of, id } = id;
            let id = id.to_base64();
            warn!("search reads {id}, one of the {of}, no more until it changes or may have, or the daemon is started again: it has stopped the work twice");
        }
    }

    /// Whether the sweep that is about to begin is owed for changes that were dropped. What was given up may be among
    /// what changed, so the sweep reads that too.
    pub(super) fn take_owed_sweep(&mut self) -> bool {
        let is_owed = self.heard.take_owed_sweep();
        if is_owed {
            self.failed.forget_given_up();
        }
        is_owed
    }

    pub(super) fn heard(&self) -> &Heard {
        &self.heard
    }

    pub(super) fn room(&self) -> &Room {
        &self.room
    }

    pub(super) fn failed(&self) -> &FailedIds {
        &self.failed
    }

    /// Whether the queries hold every record there is. Where they do not, nothing may be taken for gone.
    pub(super) fn sees_every_record(&self) -> bool {
        self.reads.every_query_is_whole() && self.heard.lost_rows().is_empty()
    }

    /// Takes the first `at_most` of what was heard, and says how many there were. What changed is tried with the
    /// others, so it no longer stands with those that failed.
    fn take(&mut self, at_most: usize) -> usize {
        self.taken = self.heard.take(at_most);
        self.failed.strike_off_changed(&self.taken);
        self.taken.ids().count()
    }

    fn handle_what_was_taken(&mut self, into: &mut impl TakesIn, tally: &mut Tally) -> Result<(), CutShort> {
        while let Some(id) = self.taken.first() {
            self.handle(id, into, tally)?;
            self.taken.first_is_done();
        }
        Ok(())
    }

    /// Handles one id, which is in hand meanwhile. An error is none of its own.
    fn handle(&mut self, id: SearchedId, into: &mut impl TakesIn, tally: &mut Tally) -> Result<(), CutShort> {
        self.stop.goes_on()?;
        self.in_hand = Some(id);
        let handled = self.read_and_hand_in(id, into, tally);
        self.in_hand = None;
        handled
    }

    fn read_and_hand_in(&mut self, id: SearchedId, into: &mut impl TakesIn, tally: &mut Tally) -> Result<(), CutShort> {
        if self.failed.is_given_up(&id) {
            into.passes_over(id);
            tally.failed += 1;
            return Ok(());
        }
        // In one go, so that no row of a query is in hand once the reads were taken back.
        let read = self.reads.with(|reads| match reads.rows.at_version(id) {
            Some(begun) => Ok(self.wait_for(reads.rows.read(begun))),
            None => Err(reads.rows.is_whole(id.of)),
        })?;
        let read = match read {
            Ok(read) => read,
            Err(is_whole) => {
                // A query that was whole told of it or listed it, and holds it no longer. One that was not whole may
                // have told of it before its rows came.
                if is_whole {
                    self.heard.loses_rows(id.of);
                }
                self.failed.strike_off(&id);
                return Ok(());
            }
        };
        if let Err(CutShort::ReadTooLong(_)) = read {
            self.stopped_the_worker(id);
        }
        let written = match read? {
            Ok(HandedIn::Record(record)) => into.record(&record.versioned()).map(|handed| (handed, 1, 0)),
            Ok(HandedIn::Relation(relation)) => into.relation(&relation.versioned()).map(|handed| (handed, 0, 1)),
            Ok(HandedIn::Nothing) => Ok((Handed::Unchanged, 0, 0)),
            Err(not_read) => {
                into.passes_over(id);
                self.fails(id, WhyFailed::NotRead, &not_read, tally);
                return Ok(());
            }
        };
        match written {
            Ok((handed, records, relations)) => {
                if handed == Handed::Written {
                    tally.records_written += records;
                    tally.relations_written += relations;
                }
                tally.recovered += usize::from(self.failed.strike_off(&id));
                Ok(())
            }
            // A sweep has counted it by itself as one that could not be read.
            Err(refused) if refused.failed_for() == Some(FailedFor::OneRecord) => {
                self.fails(id, WhyFailed::Refused, &refused, tally);
                Ok(())
            }
            Err(failed) => Err(failed.into()),
        }
    }

    /// Puts `id` with those that failed. The log has it as news once for each cause.
    fn fails(&mut self, id: SearchedId, why: WhyFailed, error: &dyn Display, tally: &mut Tally) {
        tally.failed += 1;
        let SearchedId { of, id: record } = id;
        let record = record.to_base64();
        if self.failed.add(id, why) {
            warn!("search goes on without {record}, one of the {of}, as it is now, and tries it again: {error}");
        } else {
            debug!("{record}, one of the {of}, failed for search again: {error}");
        }
    }

    /// What `read` gives, waited for on this thread until the stop comes or it has taken too long.
    fn wait_for<T>(&self, read: impl Future<Output = T>) -> Result<T, CutShort> {
        self.runtime.block_on(async {
            tokio::select! {
                biased;
                () = self.stop.comes() => Err(CutShort::Stopped),
                read = read => Ok(read),
                () = tokio::time::sleep(self.longest_read) => Err(CutShort::ReadTooLong(self.longest_read)),
            }
        })
    }

    fn prepare(&self, filling: &mut Filling<VectorTable>) -> Result<(), CutShort> {
        self.stop.goes_on()?;
        let prepared = filling.vector_index_mut().prepare().map_err(FillingError::from);
        without_a_failed_table(filling, prepared)?;
        Ok(())
    }
}

impl Tally {
    /// Whether the search index was written.
    pub(super) fn wrote(&self) -> bool {
        self.records_written + self.relations_written > 0
    }
}

#[cfg(test)]
mod tests;
