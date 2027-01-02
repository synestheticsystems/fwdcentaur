//! The reads of every project's records at once, which the daemon's services make, routing among them.

use super::ownership::Owner;
use super::{InProjectView, ProjectGraph, RecordViews};
use crate::model::*;
use crate::query::selecting;
use ankurah::ankql::ast::{Parsed, Predicate, Selection};
use ankurah::error::RetrievalError;
use ankurah::property::PropertyAccessError;
use ankurah::{Context, LiveQuery};

/// Every project's records in the daemon's node, as the daemon's services read them, which answer to
/// a change in any project: routing among them, which tells whoever a change concerns (D177). They
/// hear every project's records through standing queries that name no project, so a record whose
/// project changes stays in them, and each change is routed by the rules of the record's own project,
/// through that project's graph ([`NodeGraph::graph_of`]). Nothing that lists or shows records
/// reads through it: a list is one project's ([`ProjectGraph`]).
#[derive(Clone)]
pub struct NodeGraph {
    ctx: Context,
}

impl NodeGraph {
    /// The records of every project in the node `ctx` is a context on.
    pub fn new(ctx: Context) -> NodeGraph {
        NodeGraph { ctx }
    }

    /// Every record in the node read as `R`, of whichever project.
    pub async fn all<R: RecordViews>(&self) -> Result<Vec<R>, RetrievalError> {
        self.ctx.fetch::<R::Select>(everything()).await
    }

    /// A live query on every record in the node read as `R`, of whichever project: a record
    /// whose project changes is an update in it, never a record that leaves and another that
    /// arrives.
    pub fn query_all<R: RecordViews>(&self) -> Result<LiveQuery<R>, RetrievalError> {
        self.ctx.query::<R::Select>(everything())
    }

    /// Reads `query`, which [`Self::query_all`] opened, again by the selection it was opened with, and
    /// returns once it holds what the store gives. What it held stays, and it tells of what it gains.
    ///
    /// A live query reads the store first and is registered for changes after. So it may lack a
    /// record that was written in between, and nothing says so. Once it is registered, this read
    /// brings whatever it lacks.
    pub async fn read_again<R: RecordViews>(&self, query: &LiveQuery<R>) -> Result<(), RetrievalError> {
        query.update_selection_wait(everything()).await
    }

    /// The graph of the project `record` is in, by whose rules a change to it is routed.
    pub fn graph_of<V: InProjectView>(&self, record: &V) -> Result<ProjectGraph, PropertyAccessError> {
        Ok(ProjectGraph::bound(self.ctx.clone(), record.project_id()?, Owner::not_known()))
    }

    /// The graph of every project the node holds a record of.
    pub async fn projects(&self) -> Result<Vec<ProjectGraph>, RetrievalError> {
        let every = self.ctx.fetch::<Project>(everything()).await?;
        Ok(every.iter().map(|p| ProjectGraph::bound(self.ctx.clone(), p.id(), Owner::not_known())).collect())
    }
}

/// Every record, of which a read gives those that carry what it reads them as.
fn everything() -> Selection<Parsed> {
    selecting(Predicate::True)
}
