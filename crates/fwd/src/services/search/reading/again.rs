//! Making a standing query whole that was not ready as the services started, while the daemon runs.
//!
//! Others write by now. A live query reads the store first and is registered for changes after, and it never hears of
//! what is written in between, which nothing says. So it is read twice: once to have it registered, and once more, by
//! which it comes to hold whatever it missed.

use crate::services::search::heard::searched::{OwnQuery, SearchedQuery};
use crate::services::search::heard::{listen, Heard};
use ankurah::error::RetrievalError;
use ankurah::signals::SubscriptionGuard;
use ankurah::LiveQuery;
use ankurah_commons::cognition::IntentionView;
use fwd_core::model::{PlacementView, ScopeView};
use fwd_core::project_graph::{NodeGraph, RecordViews};
use std::future::Future;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tokio::runtime::Handle;
use tokio::task::AbortHandle;

/// A query of search's own that is whole by now.
pub(in crate::services::search) enum ReadAgain {
    Scopes(Whole<ScopeView>),
    Intentions(Whole<(PlacementView, IntentionView)>),
}

/// A live query that holds every record and hears of every change.
pub(in crate::services::search) struct Whole<R: RecordViews> {
    pub(super) query: LiveQuery<R>,
    /// The listener on it, where it was opened only now. Any other has had one since the start.
    pub(super) listens: Option<SubscriptionGuard>,
}

impl<R: RecordViews> Whole<R> {
    /// Makes `query` whole, which gives the records `of`, or opens one that `heard` hears through where the node had
    /// refused it.
    pub(super) async fn of(
        node: &NodeGraph,
        query: Option<LiveQuery<R>>,
        of: SearchedQuery,
        heard: &Arc<Heard>,
    ) -> Result<Whole<R>, RetrievalError> {
        let (query, listens) = match query {
            Some(query) => {
                // Its first read may have failed, or may not have ended yet, and it is not registered then. It is once
                // this one has ended.
                node.read_again(&query).await?;
                (query, None)
            }
            None => {
                let query = node.query_all()?;
                let listens = listen(&query, of, heard);
                query.wait_initialized().await?;
                (query, Some(listens))
            }
        };
        // It hears of whatever is written from here on, and was told of nothing that was written between the read before
        // and its registration. This read brings that.
        node.read_again(&query).await?;
        Ok(Whole { query, listens })
    }
}

/// Why a query is not whole after a try.
#[derive(Debug, thiserror::Error)]
pub(in crate::services::search) enum NotWhole {
    #[error(transparent)]
    Failed(#[from] RetrievalError),
    #[error("its rows did not come within {0:?}")]
    Late(Duration),
    #[error("it panicked")]
    Panicked,
}

/// What came of a try to make the query `of` whole.
pub(in crate::services::search) struct Tried {
    pub(in crate::services::search) of: OwnQuery,
    pub(in crate::services::search) ended: Result<(), NotWhole>,
}

/// A try to make one query whole. It runs on the runtime, so that a query which never answers holds no round up, and it
/// is ended as this is dropped.
pub(in crate::services::search) struct Trying {
    pub(in crate::services::search) of: OwnQuery,
    ended: Arc<Mutex<Option<Result<ReadAgain, NotWhole>>>>,
    task: AbortHandle,
}

impl Trying {
    /// Begins `again`, which makes the query `of` whole, for no longer than `longest`. `wake` is called once it has
    /// ended, however it did.
    pub(in crate::services::search) fn begin(
        runtime: &Handle,
        longest: Duration,
        of: OwnQuery,
        again: impl Future<Output = Result<ReadAgain, RetrievalError>> + Send + 'static,
        wake: impl FnOnce() + Send + 'static,
    ) -> Trying {
        let task = runtime.spawn(async move { tokio::time::timeout(longest, again).await });
        let trying = Trying { of, ended: Arc::default(), task: task.abort_handle() };
        let ended = Arc::clone(&trying.ended);
        // Its end is taken from outside it, where a panic is an end as well.
        runtime.spawn(async move {
            let end = match task.await {
                Ok(Ok(read)) => read.map_err(NotWhole::from),
                Ok(Err(_)) => Err(NotWhole::Late(longest)),
                Err(_) => Err(NotWhole::Panicked),
            };
            *ended.lock().unwrap_or_else(PoisonError::into_inner) = Some(end);
            wake();
        });
        trying
    }

    pub(in crate::services::search) fn has_ended(&self) -> bool {
        self.ended.lock().unwrap_or_else(PoisonError::into_inner).is_some()
    }

    /// What came of it, once, and none while it goes on.
    pub(in crate::services::search) fn take_end(&self) -> Option<Result<ReadAgain, NotWhole>> {
        self.ended.lock().unwrap_or_else(PoisonError::into_inner).take()
    }
}

impl Drop for Trying {
    fn drop(&mut self) {
        self.task.abort();
    }
}
