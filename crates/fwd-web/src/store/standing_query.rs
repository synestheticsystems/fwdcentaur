//! One of the store's standing queries with whether the daemon has answered it, by which the page
//! says of a record the query does not hold that there is none, that it may still be on its way, or
//! that the query did not load. Each query's answer is its own, so that what the page says of its
//! tasks never waits for its messages; what is made from everything the page reads waits for them all
//! (`store::standing_loaded`).

use crate::followed::Answer;
use crate::kept_query::KeptQuery;
use ankurah::component::Views;
use ankurah::error::RetrievalError;
use ankurah::signals::Get as _;
use ankurah::LiveQuery;
use futures::future::{join_all, FutureExt, LocalBoxFuture};
use fwd_core::project_graph::SelectedQuery;
use leptos::prelude::{ArcRwSignal, Get as _, Set};
use std::future::Future;
use std::ops::Deref;

/// A standing query, read as the live query it is.
pub struct StandingQuery<R: Views + Clone + 'static> {
    live: KeptQuery<R>,
    /// Whether the daemon has answered it, or it failed.
    answered: ArcRwSignal<bool>,
}

impl<R: Views + Clone + 'static> Deref for StandingQuery<R> {
    type Target = LiveQuery<R>;

    fn deref(&self) -> &LiveQuery<R> {
        &self.live
    }
}

impl<R: Views + Clone + 'static> StandingQuery<R> {
    pub fn new(live: SelectedQuery<R>) -> StandingQuery<R> {
        StandingQuery { live: KeptQuery::new(live), answered: ArcRwSignal::new(false) }
    }

    /// What the page can say of a record the query does not hold: read inside a closure, which then
    /// runs again when that changes. While a query that failed is asked for again, its record may be on
    /// its way as at first.
    pub fn answer(&self) -> Answer {
        let failure = self.live.error().get().map(|error| error.to_string());
        answer_by(failure, &self.answered, self.live.is_behind())
    }

    /// Notes that the daemon has answered the query, which the log calls `what`, once it has.
    pub fn note_answer(&'static self, what: &'static str) -> LocalBoxFuture<'static, ()> {
        note(what, self.answered.clone(), self.live.wait_durable_answered()).boxed_local()
    }
}

/// What the page can say of a record that a standing query does not hold, given why the query failed,
/// if it did, whether the daemon has answered it, and whether it is `behind`, given up since and not
/// answered again: the query keeps its own failure, which counts as an answer.
fn answer_by(failure: Option<String>, answered: &ArcRwSignal<bool>, behind: bool) -> Answer {
    match failure {
        Some(why) => Answer::Failed(why),
        None if answered.get() && !behind => Answer::NotHeld,
        None => Answer::Waiting,
    }
}

/// Notes in `answered` that a query has its `answer`, as soon as it does. A failure is logged and
/// counts as an answer, so nothing waits for it forever.
async fn note(
    what: &'static str,
    answered: ArcRwSignal<bool>,
    answer: impl Future<Output = Result<(), RetrievalError>>,
) {
    if let Err(e) = answer.await {
        tracing::warn!("the {what} query did not load: {e}");
    }
    answered.set(true);
}

/// Has each of `notes` made as its query is answered ([`StandingQuery::note_answer`]), and notes in
/// `all` that every one has been.
pub async fn note_all(notes: Vec<LocalBoxFuture<'static, ()>>, all: ArcRwSignal<bool>) {
    join_all(notes).await;
    all.set(true);
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::channel::oneshot;
    use futures::executor::LocalPool;
    use futures::task::LocalSpawnExt;
    use leptos::prelude::{untrack, GetUntracked};

    /// The daemon answers for the tasks while it has yet to answer for the messages, as it may for as
    /// long as the slowest list takes: a task the page does not hold is one the project has not, and
    /// what is made from every list goes on waiting.
    #[test]
    fn a_query_the_daemon_has_answered_waits_for_no_other() {
        let signal = || ArcRwSignal::new(false);
        let (tasks, messages, all) = (signal(), signal(), signal());
        let of = |answered: &ArcRwSignal<bool>| untrack(|| answer_by(None, answered, false));
        let (tasks_come, tasks_answer) = oneshot::channel();
        let (messages_come, messages_answer) = oneshot::channel();
        let noted = |what, answered: &ArcRwSignal<bool>, answer: oneshot::Receiver<Result<(), RetrievalError>>| {
            note(what, answered.clone(), answer.map(|answer| answer.expect("the daemon answers"))).boxed_local()
        };
        // The slower first, since the order they are waited for in decides nothing.
        let notes = vec![noted("messages", &messages, messages_answer), noted("tasks", &tasks, tasks_answer)];
        let mut page = LocalPool::new();
        page.spawner().spawn_local(note_all(notes, all.clone())).unwrap();
        page.run_until_stalled();
        assert_eq!([of(&tasks), of(&messages)], [Answer::Waiting, Answer::Waiting]);

        tasks_come.send(Ok(())).unwrap();
        page.run_until_stalled();
        assert_eq!([of(&tasks), of(&messages)], [Answer::NotHeld, Answer::Waiting], "the tasks alone have loaded");
        assert!(!all.get_untracked(), "the messages may still be on their way");

        // A query that fails has answered, so that nothing waits for it for good, and says itself why.
        messages_come.send(Err(RetrievalError::Other("the daemon is away".into()))).unwrap();
        page.run_until_stalled();
        assert!(all.get_untracked());
        let why = "the daemon is away".to_string();
        assert_eq!(untrack(|| answer_by(Some(why.clone()), &messages, true)), Answer::Failed(why));
        // Asked for again, it has yet to answer, whatever it answered before.
        assert_eq!(untrack(|| answer_by(None, &messages, true)), Answer::Waiting);
    }
}
