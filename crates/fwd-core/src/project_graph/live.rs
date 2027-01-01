//! The live reads of a project's graph: each tells of every change to what it selects, for as long
//! as its reader holds it. Which of them carry the project, and which follow a record wherever it
//! is, is the rule of the reads that answer once ([`ProjectGraph`]).

use super::selections::{
    among, answers_to_any, equals, open_questions_by, open_questions_to, relations_at_any, touching,
    unfinished_tasks_assigned_to, unfinished_tasks_assigned_to_any,
};
use super::{ProjectGraph, RecordViews};
use crate::messages::migrated::MigratedMessage;
use crate::messages::MessageParts;
use crate::model::*;
use crate::query::{comparing, selecting};
use ankurah::ankql::ast::{ComparisonOperator, Parsed, Predicate, Selection};
use ankurah::component::{Projection, Views};
use ankurah::error::RetrievalError;
use ankurah::{Context, EntityId, LiveQuery, MatchArgs, Value};
use ankurah_commons::messaging::{Message, MessageView};
use ankurah_commons::records::{Created, CreatedView};
use std::collections::BTreeSet;
use std::ops::Deref;

/// The live forms of a project's lists, and of the relations to a record.
impl ProjectGraph {
    /// A live query on the project's records that `args` selects, read as `R`.
    pub fn query<R: RecordViews>(
        &self,
        args: impl TryInto<MatchArgs<Parsed>, Error = impl Into<RetrievalError>>,
    ) -> Result<SelectedQuery<R>, RetrievalError> {
        let args = args.try_into().map_err(Into::into)?;
        SelectedQuery::open::<R::Select>(&self.ctx, self.scoped(args))
    }

    /// A live query on every record of the project's read as `R`.
    pub fn query_all<R: RecordViews>(&self) -> Result<SelectedQuery<R>, RetrievalError> {
        SelectedQuery::open::<R::Select>(&self.ctx, self.everything())
    }

    /// A live query on what [`ProjectGraph::relations_to`] reads.
    pub fn query_relations_to(
        &self,
        to: EntityId,
        kind: Option<RelationKind>,
    ) -> Result<LiveQuery<RelationView>, RetrievalError> {
        self.ctx.query::<Relation>(touching("to_id", to, kind))
    }

    /// A live query on what [`ProjectGraph::relations_to_any`] reads.
    pub fn query_relations_to_any(
        &self,
        principals: &BTreeSet<EntityId>,
        kind: RelationKind,
    ) -> Result<LiveQuery<RelationView>, RetrievalError> {
        self.ctx.query::<Relation>(relations_at_any("to_id", principals, kind))
    }
}

/// The live reads of a page that shows one project: what its records name, wherever it is. A page
/// lists one project's records ([`ProjectGraph::query_all`]) and names what they hold the ids of
/// (the far end of a relation, a message's author, a task's assignee), which may be a record of
/// another project; it names that record with its project's name, as the command line does
/// ([`ProjectGraph::follow`]), and keeps it current as it changes there.
impl ProjectGraph {
    /// A live query on the records whose ids are `ids`, read as `R`, of whichever project: the
    /// records a page names by their ids and does not list, which [`LiveFollow::follow_ids`] changes
    /// as the page names others. An id the node holds no record of as `R` is not among its
    /// results. Nothing that lists records reads through it.
    pub fn follow_live<R: RecordViews>(&self, ids: &BTreeSet<EntityId>) -> Result<LiveFollow<R>, RetrievalError> {
        let reads = Reads::Records;
        Ok(LiveFollow { query: self.ctx.query::<R::Select>(selecting(reads.predicate(ids)))?, reads })
    }

    /// A live query on the relations that other projects made from or to any of `ids`: what a page
    /// reads beside its project's own relations, so that a relation another project made, pointing
    /// at one of this project's records, shows on that record, and a record of another project
    /// shows with its own relations. It reads by the records' ids, since the store has no join
    /// that would find them by the records' project. [`LiveFollow::follow_ids`] changes the records
    /// it reads them for.
    pub fn relations_made_elsewhere_live(
        &self,
        ids: &BTreeSet<EntityId>,
    ) -> Result<LiveFollow<RelationView>, RetrievalError> {
        let reads = Reads::RelationsMadeElsewhere { here: self.project };
        Ok(LiveFollow { query: self.ctx.query::<Relation>(selecting(reads.predicate(ids)))?, reads })
    }

    /// A live query on the messages whose `field` holds the record `about`, whichever project wrote
    /// them: the conversation a page shows beneath a record, read live as
    /// [`ProjectGraph::messages_about`] reads it, so that a record of another project shows with its
    /// own conversation.
    pub fn query_messages_about(
        &self,
        field: &str,
        about: EntityId,
    ) -> Result<SelectedQuery<(PlacementView, MessageParts)>, RetrievalError> {
        let on_it = selecting(equals(field, Value::Ref(about)));
        SelectedQuery::open::<(Placement, (Message, Created, MessageRouting))>(&self.ctx, on_it)
    }

    /// A live query on every message a migration made, of every project, each with its mark: by which a
    /// page tells such a message wherever it shows one, among its project's, in a reference or in a
    /// notification (`crate::messages::migrated`). It names no property of the mark: where no record of
    /// the store carries it, the store's engine would answer a selection that does by loading every
    /// record it holds.
    pub fn query_migrated_messages(&self) -> Result<SelectedQuery<MigratedMessage>, RetrievalError> {
        SelectedQuery::open::<<MigratedMessage as RecordViews>::Select>(&self.ctx, selecting(Predicate::True))
    }

    /// A live query on every project of the node: the names by which a page names a record of
    /// another project beside it. A project is no project's record, so this lists no project's
    /// records.
    pub fn query_projects(&self) -> Result<SelectedQuery<ProjectView>, RetrievalError> {
        SelectedQuery::open::<Project>(&self.ctx, selecting(Predicate::True))
    }
}

/// The live forms of the reads of what an agent holds, each given one principal's id, several
/// principals' or several messages', and building its own selection, as the reads do, and of the
/// following of an id one of its records holds: what a view that follows a working set listens to,
/// to read it again when one of them changes (`live_read`). Those of questions and of answers read no
/// more of a message than they select it by, since a change to any component of a record is told all
/// the same.
impl ProjectGraph {
    /// A live query on what [`ProjectGraph::unfinished_tasks_assigned_to`] reads.
    pub fn query_unfinished_tasks_assigned_to(&self, principal: EntityId) -> anyhow::Result<LiveQuery<TaskView>> {
        Ok(self.ctx.query::<Task>(unfinished_tasks_assigned_to(principal)?)?)
    }

    /// A live query on what [`ProjectGraph::unfinished_tasks_assigned_to_any`] reads.
    pub fn query_unfinished_tasks_assigned_to_any(
        &self,
        principals: &BTreeSet<EntityId>,
    ) -> anyhow::Result<LiveQuery<TaskView>> {
        Ok(self.ctx.query::<Task>(unfinished_tasks_assigned_to_any(principals)?)?)
    }

    /// A live query on what [`ProjectGraph::open_questions_by`] reads.
    pub fn query_open_questions_by(
        &self,
        principal: EntityId,
    ) -> anyhow::Result<LiveQuery<(PlacementView, (CreatedView, MessageRoutingView))>> {
        Ok(self.ctx.query::<(Placement, (Created, MessageRouting))>(open_questions_by(principal)?)?)
    }

    /// A live query on what [`ProjectGraph::open_questions_to`] reads.
    pub fn query_open_questions_to(
        &self,
        principal: EntityId,
    ) -> anyhow::Result<LiveQuery<(PlacementView, MessageRoutingView)>> {
        Ok(self.ctx.query::<(Placement, MessageRouting)>(open_questions_to(principal)?)?)
    }

    /// A live query on what [`ProjectGraph::answers_to_any`] reads, all of it at once.
    pub fn query_answers_to_any(
        &self,
        messages: &BTreeSet<EntityId>,
    ) -> anyhow::Result<SelectedQuery<(PlacementView, MessageView)>> {
        Ok(SelectedQuery::open::<(Placement, Message)>(&self.ctx, answers_to_any(messages)?)?)
    }

    /// A live query on the record `id` read as `R`, wherever it is: the live form of following
    /// an id a record holds ([`ProjectGraph::follow`]), which tells of each change to the record
    /// the id names, in whichever of its components, its move to another project among them. An
    /// id the node holds no record of as `R` gives it no result.
    pub fn query_followed<R: RecordViews>(&self, id: EntityId) -> Result<LiveQuery<R>, RetrievalError> {
        self.ctx.query::<R::Select>(selecting(equals("id", Value::Ref(id))))
    }
}

/// A live query with what it selects, by which it can be asked for again: Ankurah gives a query up for
/// good when its peer answers the asking with an error, and takes it up again only under a selection
/// given anew, which the query does not give back.
#[derive(Clone)]
pub struct SelectedQuery<R: Views> {
    query: LiveQuery<R>,
    selection: Selection<Parsed>,
}

impl<R: Views> SelectedQuery<R> {
    /// Opens the query on what `args` selects of `P`, whose views are `R`.
    pub(super) fn open<P: Projection<Views = R>>(
        ctx: &Context,
        args: impl Into<MatchArgs<Parsed>>,
    ) -> Result<Self, RetrievalError> {
        let args = args.into();
        let selection = args.selection.clone();
        Ok(SelectedQuery { query: ctx.query::<P>(args)?, selection })
    }

    /// Asks the peer again for what the query selects. Its results and its listeners stay, and what
    /// came or left since is told as changes; its error is cleared until the peer has answered.
    pub fn ask_again(&self) -> Result<(), RetrievalError> {
        self.query.update_selection(self.selection.clone())
    }
}

impl<R: Views> Deref for SelectedQuery<R> {
    type Target = LiveQuery<R>;

    fn deref(&self) -> &LiveQuery<R> {
        &self.query
    }
}

impl<R: Views> From<SelectedQuery<R>> for LiveQuery<R> {
    fn from(selected: SelectedQuery<R>) -> LiveQuery<R> {
        selected.query
    }
}

/// What a [`LiveFollow`] reads for the ids it is given.
#[derive(Clone, Copy)]
enum Reads {
    /// The records with those ids.
    Records,
    /// The relations from or to those ids that a project other than `here` made.
    RelationsMadeElsewhere { here: EntityId },
}

impl Reads {
    fn predicate(self, ids: &BTreeSet<EntityId>) -> Predicate<Parsed> {
        // No id selects nothing.
        if ids.is_empty() {
            return Predicate::False;
        }
        match self {
            Reads::Records => among("id", ids),
            Reads::RelationsMadeElsewhere { here } => {
                let elsewhere = comparing("project", ComparisonOperator::NotEqual, Value::Ref(here));
                let touching = Predicate::Or(Box::new(among("from_id", ids)), Box::new(among("to_id", ids)));
                Predicate::And(Box::new(elsewhere), Box::new(touching))
            }
        }
    }
}

/// A live query a page reads what its records name through ([`ProjectGraph::follow_live`],
/// [`ProjectGraph::relations_made_elsewhere_live`]), over ids it changes as the page names others.
#[derive(Clone)]
pub struct LiveFollow<R: RecordViews> {
    query: LiveQuery<R>,
    reads: Reads,
}

impl<R: RecordViews> LiveFollow<R> {
    /// The live query, to read its results and wait for the daemon's answer.
    pub fn live(&self) -> &LiveQuery<R> {
        &self.query
    }

    /// Reads for `ids` from now on, in place of the ids it read for: what no longer matches leaves
    /// the results and what now matches arrives, each a change of its own.
    pub fn follow_ids(&self, ids: &BTreeSet<EntityId>) -> Result<(), RetrievalError> {
        self.query.update_selection(selecting(self.reads.predicate(ids)))
    }
}
