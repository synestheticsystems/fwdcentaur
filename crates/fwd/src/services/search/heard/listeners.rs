//! The listeners on the standing queries whose records are searched.

use super::searched::SearchedQuery;
use super::{listen, Heard};
use crate::services::standing_queries::StandingQueries;
use ankurah::signals::SubscriptionGuard;
use std::sync::{Arc, Mutex, PoisonError};

/// The listeners, for as long as somebody takes what they put down.
pub(in crate::services::search) struct Listeners {
    /// None once they are let go, which may be while another is added.
    guards: Mutex<Option<Vec<SubscriptionGuard>>>,
    heard: Arc<Heard>,
}

impl Listeners {
    /// Has `heard` hear through `queries`. One that was not ready is listened to as well, since it tells of changes
    /// all the same. There is none where the node refused to open it.
    pub(in crate::services::search) fn to(queries: &StandingQueries, heard: &Arc<Heard>) -> Listeners {
        let guards = [
            Some(listen(&queries.messages, SearchedQuery::Messages, heard)),
            Some(listen(&queries.tasks, SearchedQuery::Tasks, heard)),
            Some(listen(&queries.relations, SearchedQuery::Relations, heard)),
            Some(listen(&queries.decisions, SearchedQuery::Decisions, heard)),
            queries.scopes.query().map(|scopes| listen(scopes, SearchedQuery::Scopes, heard)),
            queries.intentions.query().map(|intentions| listen(intentions, SearchedQuery::Intentions, heard)),
        ];
        Listeners { guards: Mutex::new(Some(guards.into_iter().flatten().collect())), heard: Arc::clone(heard) }
    }

    /// Keeps `listener` too, which stands on a query that was opened since.
    pub(in crate::services::search) fn add(&self, listener: SubscriptionGuard) {
        if let Some(guards) = &mut *self.guards.lock().unwrap_or_else(PoisonError::into_inner) {
            guards.push(listener);
        }
    }

    /// Hears no more, and forgets what waits: nobody takes it from now on.
    pub(in crate::services::search) fn let_go(&self) {
        let guards = self.guards.lock().unwrap_or_else(PoisonError::into_inner).take();
        drop(guards);
        self.heard.forget_what_waits();
    }
}
