//! What the worker has of the store, and the life of a query of search's own that is being read again.

use super::again::{Tried, Trying};
use super::lent::Lent;
use super::ReadsRecords;
use crate::services::search::failures::cut_short::CutShort;
use crate::services::search::heard::listeners::Listeners;
use crate::services::search::heard::searched::{OwnQuery, SearchedQuery};
use crate::services::search::heard::Heard;
use std::sync::Arc;
use std::time::Duration;
use tokio::runtime::Handle;

/// What the worker has of the store: what reads it, and the one try to make a query of search's own whole that is under
/// way.
pub(in crate::services::search) struct Reads<R> {
    pub(in crate::services::search) rows: R,
    trying: Option<Trying>,
    /// Runs a try.
    runtime: Handle,
    /// Hears through a query that is opened only now, and wakes the worker as a try ends.
    heard: Arc<Heard>,
}

impl<R> Reads<R> {
    pub(in crate::services::search) fn of(rows: R, runtime: Handle, heard: Arc<Heard>) -> Reads<R> {
        Reads { rows, trying: None, runtime, heard }
    }
}

impl<R: ReadsRecords> Lent<Reads<R>> {
    /// None is once the reads were taken back.
    pub(in crate::services::search) fn every_query_is_whole(&self) -> bool {
        let are_whole = |reads: &mut Reads<R>| SearchedQuery::ALL.into_iter().all(|of| reads.rows.is_whole(of));
        self.with(are_whole).unwrap_or(false)
    }

    pub(in crate::services::search) fn is_whole(&self, of: OwnQuery) -> bool {
        self.with(|reads| reads.rows.is_whole(of.into())).unwrap_or(false)
    }

    /// Begins to make the query `of` whole, for no longer than `longest`. The worker is woken as that ends.
    pub(in crate::services::search) fn try_to_read_again(
        &self,
        of: OwnQuery,
        longest: Duration,
    ) -> Result<(), CutShort> {
        self.with(|reads| {
            let (again, heard) = (reads.rows.read_again(of, &reads.heard), Arc::clone(&reads.heard));
            reads.trying = Some(Trying::begin(&reads.runtime, longest, of, again, move || heard.wake()));
        })
    }

    /// Whether the try that is under way has ended, and none where none is.
    pub(in crate::services::search) fn try_has_ended(&self) -> Option<bool> {
        self.with(|reads| reads.trying.as_ref().map(Trying::has_ended)).ok().flatten()
    }

    /// Takes the end of the try, and reads through its query from now on where that is whole. It is not called while a
    /// sweep walks, which has not walked that query. What listens to a query that was opened only now is added to
    /// `listeners`.
    pub(in crate::services::search) fn end_try(&self, listeners: &Listeners) -> Result<Option<Tried>, CutShort> {
        self.with(|reads| {
            let trying = reads.trying.take()?;
            let ended = trying.take_end()?.map(|again| {
                if let Some(listener) = reads.rows.takes(again) {
                    listeners.add(listener);
                }
            });
            Some(Tried { of: trying.of, ended })
        })
    }
}
