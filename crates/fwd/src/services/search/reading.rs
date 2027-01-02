//! From an id to what the search index is handed of its record.
//!
//! Nothing selects records in the store for that. A record comes from the rows that a standing query holds already,
//! whose views carry every component the record has, and its other components are read from that view
//! (`ProjectGraph::component_of`). A read that named a property could have to go over every record of the store,
//! and would fail for any one of them that does not read. A standing query alone is read again where it was not ready at
//! the start (`again`), by the selection that it was opened with, which names no property.

pub(super) mod again;
pub(super) mod lent;
pub(super) mod reads;

use super::heard::searched::{OwnQuery, SearchedId, SearchedQuery};
use super::heard::Heard;
use crate::search_records::not_read::NotRead;
use crate::search_records::to_index::at_version::AtVersion;
use crate::search_records::to_index::record::StoredRecord;
use crate::search_records::to_index::relation::StoredRelation;
use crate::services::standing_queries::{OptionalQuery, StandingQueries};
use again::{ReadAgain, Whole};
use ankurah::error::RetrievalError;
use ankurah::signals::SubscriptionGuard;
use ankurah::{EntityId, LiveQuery};
use ankurah_commons::cognition::IntentionView;
use fwd_core::messages::MessageParts;
use fwd_core::model::{DecisionView, PlacementView, RelationView, ScopeView, TaskView};
use fwd_core::project_graph::{NodeGraph, RecordViews};
use std::convert::Infallible;
use std::future::Future;
use std::sync::Arc;

/// What the worker reads records through. The steps are apart so that a change can come between any two of them,
/// as it can in a daemon.
pub(super) trait ReadsRecords: Send {
    /// Whether the query `of` was opened in time, or was read again since ([`Self::takes`]), so that it holds every
    /// record and hears of every change, but for what it lost since (`Heard::lost_rows`).
    fn is_whole(&self, of: SearchedQuery) -> bool;

    /// The ids of everything that the query `of` holds.
    fn all(&self, of: SearchedQuery) -> Result<Vec<EntityId>, NotHeld>;

    /// The record at the version it has now, and none when its query does not hold it.
    fn at_version(&self, id: SearchedId) -> Option<Begun>;

    /// What the search index is handed of it.
    fn read(&self, begun: Begun) -> impl Future<Output = Result<HandedIn, NotRead>> + Send;

    /// Makes the query `of` whole, which is not, and has `heard` hear through it where no listener stands on it yet.
    /// Nothing is read through what this gives before [`Self::takes`].
    fn read_again(
        &self,
        of: OwnQuery,
        heard: &Arc<Heard>,
    ) -> impl Future<Output = Result<ReadAgain, RetrievalError>> + Send + 'static;

    /// Reads through a query that was made whole from now on. Gives the listener on it, where it has a new one.
    fn takes(&mut self, again: ReadAgain) -> Option<SubscriptionGuard>;
}

/// The query does not hold every record it should, so what it holds is no list of what there is.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("the standing query of {0} does not hold its rows")]
pub(super) struct NotHeld(pub(super) SearchedQuery);

/// A record or a relation whose version was read, and none of its fields yet.
#[derive(Debug)]
pub(super) enum Begun {
    Message(AtVersion<(PlacementView, MessageParts)>),
    Task(AtVersion<TaskView>),
    Relation(AtVersion<RelationView>),
    Decision(AtVersion<DecisionView>),
    Scope(AtVersion<ScopeView>),
    Intention(AtVersion<(PlacementView, IntentionView)>),
}

/// What there is to hand in of a record or of a relation.
#[derive(Debug)]
pub(super) enum HandedIn {
    Record(StoredRecord),
    Relation(StoredRelation),
    /// A relation that search has no use for ([`StoredRelation::read`]).
    Nothing,
}

/// What may have changed in the store.
pub(super) enum Changed {
    Everything,
}

/// What has changed in the store since the search index was last level with it: the question that a daemon asks as it
/// starts to keep it.
///
/// Everything may have, and there is no other answer today. Another daemon, or an older build that kept no search
/// index, may have written since, and the store cannot say what changed after a place in it. So the whole store is
/// compared with the search index, record by record.
pub(super) fn changed_since_it_was_level() -> Changed {
    // TODO: answer with a list of what changed, by Ankurah's digest tree, once a release of Ankurah keeps one over a
    // node's records. Such a tree has a digest over each part of a collection's records, each record by its id and its
    // version. Two sides that each keep one find the records in which they differ by comparing digests, and go over
    // none of the parts that are the same. The search index would then keep one of what it holds, the two would be
    // compared here, and `Changed` would have a case with the ids of the records that differ. The worker would hand
    // in those, and sweep over everything only for what no list names. Each other place that reads or keeps more for
    // want of this answer has a TODO that names this function.
    Changed::Everything
}

/// Reads records from the daemon's standing queries.
pub(super) struct FromStandingQueries {
    node: NodeGraph,
    messages: Rows<(PlacementView, MessageParts)>,
    tasks: Rows<TaskView>,
    relations: Rows<RelationView>,
    decisions: Rows<DecisionView>,
    scopes: Rows<ScopeView>,
    intentions: Rows<(PlacementView, IntentionView)>,
}

impl FromStandingQueries {
    /// Reads from `queries`, which are open on the node `node` reads.
    pub(super) fn of(node: NodeGraph, queries: &StandingQueries) -> FromStandingQueries {
        FromStandingQueries {
            node,
            messages: Rows::of(&queries.messages),
            tasks: Rows::of(&queries.tasks),
            relations: Rows::of(&queries.relations),
            decisions: Rows::of(&queries.decisions),
            scopes: Rows::of_optional(&queries.scopes),
            intentions: Rows::of_optional(&queries.intentions),
        }
    }
}

impl ReadsRecords for FromStandingQueries {
    fn is_whole(&self, of: SearchedQuery) -> bool {
        match of {
            SearchedQuery::Messages => self.messages.whole,
            SearchedQuery::Tasks => self.tasks.whole,
            SearchedQuery::Relations => self.relations.whole,
            SearchedQuery::Decisions => self.decisions.whole,
            SearchedQuery::Scopes => self.scopes.whole,
            SearchedQuery::Intentions => self.intentions.whole,
        }
    }

    fn all(&self, of: SearchedQuery) -> Result<Vec<EntityId>, NotHeld> {
        match of {
            SearchedQuery::Messages => self.messages.ids(),
            SearchedQuery::Tasks => self.tasks.ids(),
            SearchedQuery::Relations => self.relations.ids(),
            SearchedQuery::Decisions => self.decisions.ids(),
            SearchedQuery::Scopes => self.scopes.ids(),
            SearchedQuery::Intentions => self.intentions.ids(),
        }
        .ok_or(NotHeld(of))
    }

    fn at_version(&self, SearchedId { of, id }: SearchedId) -> Option<Begun> {
        match of {
            SearchedQuery::Messages => self.messages.at_version(&id).map(Begun::Message),
            SearchedQuery::Tasks => self.tasks.at_version(&id).map(Begun::Task),
            SearchedQuery::Relations => self.relations.at_version(&id).map(Begun::Relation),
            SearchedQuery::Decisions => self.decisions.at_version(&id).map(Begun::Decision),
            SearchedQuery::Scopes => self.scopes.at_version(&id).map(Begun::Scope),
            SearchedQuery::Intentions => self.intentions.at_version(&id).map(Begun::Intention),
        }
    }

    async fn read(&self, begun: Begun) -> Result<HandedIn, NotRead> {
        Ok(HandedIn::Record(match begun {
            Begun::Message(message) => StoredRecord::message(message)?,
            Begun::Task(task) => StoredRecord::task(&task.graph(&self.node)?, task).await?,
            Begun::Decision(decision) => StoredRecord::decision(&decision.graph(&self.node)?, decision).await?,
            Begun::Scope(scope) => StoredRecord::scope(&scope.graph(&self.node)?, scope).await?,
            Begun::Intention(intention) => StoredRecord::intention(&intention.graph(&self.node)?, intention).await?,
            Begun::Relation(relation) => {
                // The query held its rows before anything could be written through the daemon, and a relation
                // that a mention starts at is committed before the mention or with it. So one that the query does
                // not hold is no relation.
                //
                // The two may be committed together, and Ankurah then adds them to the query's rows one after the
                // other. A sweep that reads the mention in between takes what it starts at for no relation, and hands
                // it in. That does no harm: the search index has no row for what the mention starts at, and finds
                // nothing by a tie of a record that it does not hold.
                let is_a_relation = |id| Ok::<_, Infallible>(self.relations.hold(&id));
                let relation = StoredRelation::read(relation, is_a_relation)?;
                return Ok(relation.map_or(HandedIn::Nothing, HandedIn::Relation));
            }
        }))
    }

    fn read_again(
        &self,
        of: OwnQuery,
        heard: &Arc<Heard>,
    ) -> impl Future<Output = Result<ReadAgain, RetrievalError>> + Send + 'static {
        let (node, heard) = (self.node.clone(), Arc::clone(heard));
        let (scopes, intentions) = (self.scopes.query.clone(), self.intentions.query.clone());
        async move {
            Ok(match of {
                OwnQuery::Scopes => ReadAgain::Scopes(Whole::of(&node, scopes, of.into(), &heard).await?),
                OwnQuery::Intentions => ReadAgain::Intentions(Whole::of(&node, intentions, of.into(), &heard).await?),
            })
        }
    }

    fn takes(&mut self, again: ReadAgain) -> Option<SubscriptionGuard> {
        match again {
            ReadAgain::Scopes(whole) => self.scopes.becomes(whole),
            ReadAgain::Intentions(whole) => self.intentions.becomes(whole),
        }
    }
}

/// The rows of one standing query.
struct Rows<R: RecordViews> {
    /// None where the node refused to open it.
    query: Option<LiveQuery<R>>,
    /// Whether it held them before anything could be written that it would not have been told of, or was made whole
    /// since. One that came by them later has a row for a record that it was told of since, and may lack any other.
    whole: bool,
}

impl<R: RecordViews> Rows<R> {
    fn of(query: &LiveQuery<R>) -> Rows<R> {
        Rows { query: Some(query.clone()), whole: true }
    }

    fn of_optional(optional: &OptionalQuery<R>) -> Rows<R> {
        Rows { query: optional.query().cloned(), whole: optional.why_unready().is_none() }
    }

    fn becomes(&mut self, Whole { query, listens }: Whole<R>) -> Option<SubscriptionGuard> {
        *self = Rows { query: Some(query), whole: true };
        listens
    }

    /// The ids of every row, and none where the query is not whole. A query whose node is reset says that it is
    /// not loaded before it lets its rows go, so that is asked once the ids are read.
    fn ids(&self) -> Option<Vec<EntityId>> {
        let query = self.query.as_ref().filter(|_| self.whole)?;
        let ids = query.ids();
        query.loaded().then_some(ids)
    }

    fn hold(&self, id: &EntityId) -> bool {
        self.query.as_ref().is_some_and(|query| query.resultset().contains_key(id))
    }

    fn at_version(&self, id: &EntityId) -> Option<AtVersion<R>> {
        self.query.as_ref()?.resultset().by_id(id).map(AtVersion::of)
    }
}

#[cfg(test)]
mod tests;
