//! The page's live queries, each asked for again once Ankurah has given it up.
//!
//! When a connection comes back, Ankurah asks the server for every live query again by itself. One
//! that the server answers with an error, or whose answer the page cannot write into its own store, it
//! gives up for good: what the query held stays on the page, and no change to it arrives any more,
//! though the connection is up. It says so in the query's own error, which comes with or after the
//! server's answer and so after the connection is back. A server's page loses its connection often,
//! since what stands in front of the server ends each after a while, so such a page listens to that
//! error ([`Keeping`]) and asks again after at most 1 s, then 2 s, doubling up to 30 s, until the query
//! has loaded. Meanwhile the header does not say that the page is connected, and once a query has failed
//! again the bar above it says that the page may be out of date (`app.rs`).
//!
//! A daemon's page asks for nothing again, and its header and its bar never hear of a query given up.

#[cfg(not(test))]
use crate::session::sleep_ms;
use ankurah::component::Views;
use ankurah::error::RetrievalError;
use ankurah::signals::{Read, Wait};
use ankurah::LiveQuery;
use futures::future::{FutureExt, RemoteHandle};
use fwd_core::project_graph::SelectedQuery;
#[cfg(not(test))]
use js_sys::Math::random;
use leptos::prelude::{ArcRwSignal, Get, Set, Update};
use leptos::task::spawn_local;
use std::future::Future;
use std::ops::Deref;
use std::sync::Arc;
#[cfg(test)]
use tests::{random, sleep_ms};

/// The longest wait before a query given up is asked for again, doubled after each failure up to
/// [`MAX_WAIT_MS`]: the wait itself is part of it, by chance ([`wait_within`]).
const FIRST_WAIT_MS: i32 = 1_000;
const MAX_WAIT_MS: i32 = 30_000;

/// How many of the page's live queries do not follow changes now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GivenUp {
    /// Those given up and not answered since.
    queries: usize,
    /// Those of them that were asked for again and failed again.
    failed_again: usize,
}

impl GivenUp {
    /// A page of which `queries` are given up, `failed_again` of them once more.
    #[cfg(test)]
    pub fn of(queries: usize, failed_again: usize) -> GivenUp {
        GivenUp { queries, failed_again }
    }

    /// Whether any does not follow changes.
    pub fn any(self) -> bool {
        self.queries > 0
    }

    /// Whether asking again has failed for any, so that the page may stay as it is.
    pub fn any_failed_again(self) -> bool {
        self.failed_again > 0
    }
}

thread_local! {
    /// The page's own count. A page runs on one thread, and so does each test, which then has a count
    /// that no other test changes.
    static GIVEN_UP: ArcRwSignal<GivenUp> = ArcRwSignal::new(GivenUp::default());
}

/// How many of the page's live queries do not follow changes now, for the header and the bar above it.
pub fn given_up() -> ArcRwSignal<GivenUp> {
    GIVEN_UP.with(Clone::clone)
}

/// A live query of the page, read as the live query it is, and kept for as long as its holder has it.
pub struct KeptQuery<R: Views + Clone + 'static> {
    query: SelectedQuery<R>,
    keeping: Keeping,
}

impl<R: Views + Clone + 'static> KeptQuery<R> {
    pub fn new(query: SelectedQuery<R>) -> KeptQuery<R> {
        let keeping = Keeping::of(query.error(), {
            let query = query.clone();
            move || {
                let asked = query.ask_again();
                let query = query.clone();
                async move {
                    asked?;
                    query.wait_durable_answered().await
                }
            }
        });
        KeptQuery { query, keeping }
    }

    /// Whether the query was given up and the server has not answered it since, so that what it does
    /// not hold may be there all the same: read inside a closure, which then runs again when that
    /// changes.
    pub fn is_behind(&self) -> bool {
        self.keeping.behind.get()
    }
}

impl<R: Views + Clone + 'static> Deref for KeptQuery<R> {
    type Target = LiveQuery<R>;

    fn deref(&self) -> &LiveQuery<R> {
        &self.query
    }
}

/// Has one live query asked for again each time Ankurah gives it up, until this is dropped.
pub struct Keeping {
    /// Whether the query was given up and not answered since.
    behind: ArcRwSignal<bool>,
    _asking: Option<RemoteHandle<()>>,
}

impl Keeping {
    /// Keeps the query whose own error is `error`: `ask_again` asks the server for it again, and is
    /// done with the server's answer. Only a server's page asks.
    pub fn of<A>(error: Read<Option<Arc<RetrievalError>>>, ask_again: impl Fn() -> A + 'static) -> Keeping
    where
        A: Future<Output = Result<(), RetrievalError>> + 'static,
    {
        let behind = ArcRwSignal::new(false);
        let _asking = cfg!(feature = "cloud").then(|| {
            let (asking, handle) = keep(error, ask_again, behind.clone()).remote_handle();
            spawn_local(asking);
            handle
        });
        Keeping { behind, _asking }
    }
}

/// Waits for the query to be given up, asks again until the server answers, and waits once more.
async fn keep<A>(error: Read<Option<Arc<RetrievalError>>>, ask_again: impl Fn() -> A, behind: ArcRwSignal<bool>)
where
    A: Future<Output = Result<(), RetrievalError>>,
{
    loop {
        error.wait_for(Option::is_some).await;
        let mut counted = Counted::given_up(behind.clone());
        let mut wait_ms = FIRST_WAIT_MS;
        loop {
            sleep_ms(wait_within(wait_ms, random())).await;
            let Err(error) = ask_again().await else { break };
            tracing::warn!("a live query was asked for again and failed: {error}");
            counted.failed_again();
            wait_ms = (wait_ms * 2).min(MAX_WAIT_MS);
        }
    }
}

/// A wait from half of `longest_ms` up to it, by `chance`, from 0 to 1: the pages whose queries
/// a server failed at together do not ask it again together.
fn wait_within(longest_ms: i32, chance: f64) -> i32 {
    let half = longest_ms / 2;
    half + (f64::from(longest_ms - half) * chance) as i32
}

/// One query's part in [`GivenUp`], taken back when it follows changes again or its holder is gone.
struct Counted {
    behind: ArcRwSignal<bool>,
    failed_again: bool,
}

impl Counted {
    fn given_up(behind: ArcRwSignal<bool>) -> Counted {
        behind.set(true);
        given_up().update(|page| page.queries += 1);
        Counted { behind, failed_again: false }
    }

    fn failed_again(&mut self) {
        if !self.failed_again {
            self.failed_again = true;
            given_up().update(|page| page.failed_again += 1);
        }
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        self.behind.set(false);
        given_up().update(|page| {
            page.queries -= 1;
            page.failed_again -= usize::from(self.failed_again);
        });
    }
}

#[cfg(test)]
pub mod tests;
