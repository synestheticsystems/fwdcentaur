//! One project's records in the node a daemon keeps for every project it hosts (docs/DECISIONS.md,
//! D135). Each record names its project (`model::Project`), and the project groups it with the
//! project's other records: "a project is just a grouping, and a mandatory filter term for listing
//! on any given screen, but it shouldn't cause relationships not to be rendered" (D176, Daniel,
//! 2026-11-12). This module holds the rule for which reads carry the project, so that no operation
//! decides it for itself:
//!
//! - Every list and every live query is one project's: [`ProjectGraph::fetch`], `all`, `query` and
//!   `query_all` add the project to what they select, so a screen or a list shows one project's
//!   records. A record read by its id ([`ProjectGraph::get`]) is the project's, and a transaction
//!   ([`ProjectTransaction`]) makes and changes only the project's records, but for the two writes
//!   named below.
//! - What connects records is read wherever in the node it is. The relations that touch a record
//!   are read by that record's id ([`ProjectGraph::relations_from`], `relations_to`, `relation`),
//!   and so are the messages about it ([`ProjectGraph::messages_about`]), whichever project made
//!   them, so a relation made in another project shows on the record it points at, and a command
//!   that changes a relation runs in the project that made it, as any command that acts on a
//!   record of another project does. An id a record holds (a relation's
//!   end, a message's author, a task's assignee or scope, a cited decision) is followed wherever
//!   its record is ([`ProjectGraph::follow`]), and the record comes with its project, which a
//!   reader names beside it; a view that shows such a record listens to it wherever it is
//!   ([`ProjectGraph::query_followed`]).
//! - An id someone types names a record of any project (D181): the resolver reads the former ids
//!   that start with it ([`ProjectGraph::former_ids_starting`]), the project's ids that start with
//!   it ([`ProjectGraph::ids_starting`]) and, when no record of the project has an id that starts
//!   with it, every project's ([`ProjectGraph::ids_in_every_project`]), and a command that acts on
//!   a record of another project runs in that project, as if it had been run there.
//! - The routing service alone hears every project's records, through [`NodeGraph`], whose
//!   standing queries name no project (D177), and it routes each change through the graph of the
//!   record's own project ([`ProjectGraph::graph_of`]), so that each rule is read where its subject
//!   is and each notification is made in its recipient's project.
//! - What an agent holds is read wherever it now is, since a task moved to another project keeps
//!   its assignee, and its messages their authors and addressees (`task_move`): three reads, each
//!   given one principal's id and building its own selection here, find the tasks assigned to it
//!   ([`ProjectGraph::unfinished_tasks_assigned_to`]), the open questions it asked
//!   ([`ProjectGraph::open_questions_by`]) and those asked of it by its id
//!   ([`ProjectGraph::open_questions_to`]) in every project, each with its project, which the
//!   reader names beside it (`working_set`); a fourth, given a question's id, the answers in its
//!   thread ([`ProjectGraph::answers_to`]), wherever they were written (`session_view`); and a
//!   fifth, given several principals' ids, the unfinished tasks assigned to any of them
//!   ([`ProjectGraph::unfinished_tasks_assigned_to_any`]), which reads those of a session's retired
//!   principals at once, however many it has. Each has a live form that follows the same rule. No
//!   read takes a caller's selection across projects.
//! - Which principal session a Claude Code conversation belongs to is read wherever it was recorded
//!   ([`ProjectGraph::sessions_of_conversation`], `conversations`), since a session's agents act in
//!   several projects and the record names only the one its command ran in.
//!
//! - A page shows one project's lists from live queries that carry the project, and names what
//!   their records hold the ids of through live reads that carry none ([`ProjectGraph::follow_live`],
//!   [`ProjectGraph::relations_made_elsewhere_live`], [`ProjectGraph::query_messages_about`],
//!   [`ProjectGraph::query_projects`]): each holds what a reader names by id, so a record of another
//!   project is shown with its project and its conversation, and no list reads through them. An id
//!   that its records or its address hold from before a renumbering is looked for among the former
//!   ids of every project, of which the project's own decide
//!   ([`ProjectGraph::record_formerly`]).
//!
//! - A record is read through the view of the component that names its project, alone or beside
//!   the views of its other components, by the same reads and under the same rule (`record`). A
//!   record built on the Commons' models names no project: the `Placement` component on its
//!   entity does (`model::Placement`), so a list reads its components with its `Placement` in one
//!   selection that carries the project, and one read by its id is the project's or followed into
//!   its own.
//!
//! - A record changes project in one write alone, [`ProjectTransaction::take_in`], which a task's
//!   move to another project makes (`task_move`), and a record of another project is changed
//!   where it is in one other, [`ProjectTransaction::rebind_of_any_project`], which the move of a
//!   principal session's principals to its key makes (`session_key`); every other write of a
//!   project's graph makes and changes that project's records alone.
//!
//! The Ankurah context the graph wraps never leaves this module, so an operation that left the
//! project out of a list would not compile. A record's project is read each time and never
//! remembered, so a record moved to another project leaves this graph's lists and live queries and
//! joins the other's.

use crate::model::*;
use crate::ops::{ASKS_KEY, ASKS_PROJECT};
use crate::query::{with_id, with_ids, with_string};
use ankurah::ankql::ast::{ComparisonOperator, Expr, Parsed, PathExpr, Predicate, Selection};
use ankurah::component::{Component, MutableBorrow};
use ankurah::error::{MutationError, RetrievalError};
use ankurah::property::{PropertyAccessError, PropertyError};
use ankurah::transaction::Transaction;
use ankurah::{Context, EntityId, LiveQuery, MatchArgs, Ref, Value, View};
use ankurah_commons::cognition::Intention;
use ankurah_commons::records::{Title, TitleView};
use std::collections::BTreeSet;
use uuid::Uuid;

mod conversations;
mod record;

pub use record::{NewRecord, Parts, RecordViews};

/// A component whose records each name their project: the eight components of a project's work,
/// [`FormerId`], [`SessionConversation`], and [`Placement`], which places a record built on the
/// Commons' components.
pub trait InProject: Component {
    /// The project the record names.
    fn project_ref(&self) -> Ref<Project>;
}

/// The view of a record that names its project: what a [`ProjectGraph`] reads a record through,
/// alone or beside the views of the record's other components ([`RecordViews`]). It names its
/// component by its bound, so that the graph takes the component, which Ankurah's reads name, from
/// the view a caller writes.
pub trait InProjectView: View<Model: InProject<View = Self>> + Clone + Send + Sync + 'static {
    /// The project the record names.
    fn project_id(&self) -> Result<EntityId, PropertyAccessError>;

    /// Names `project` as the project of the record `record` changes: what
    /// [`ProjectTransaction::take_in`] writes.
    fn name_project(
        record: &<Self::Model as Component>::Mutable,
        project: &Ref<Project>,
    ) -> Result<(), PropertyAccessError>;
}

macro_rules! in_project {
    ($($component:ty => $view:ty),* $(,)?) => {$(
        impl InProject for $component {
            fn project_ref(&self) -> Ref<Project> {
                self.project
            }
        }
        impl InProjectView for $view {
            fn project_id(&self) -> Result<EntityId, PropertyAccessError> {
                Ok(self.project()?.id().map_err(PropertyError::from)?)
            }

            fn name_project(
                record: &<$component as Component>::Mutable,
                project: &Ref<Project>,
            ) -> Result<(), PropertyAccessError> {
                record.project()?.set(project)
            }
        }
    )*};
}

in_project!(
    Principal => PrincipalView,
    Task => TaskView,
    Relation => RelationView,
    CodeAnchor => CodeAnchorView,
    Message => MessageView,
    Notification => NotificationView,
    Scope => ScopeView,
    Decision => DecisionView,
    FormerId => FormerIdView,
    SessionConversation => SessionConversationView,
    Placement => PlacementView,
);

/// Why a project's graph could not be opened, or refused a write.
#[derive(Debug, thiserror::Error)]
pub enum ProjectGraphError {
    /// The store holds no record of the project: the daemon makes it as it hosts the project,
    /// before it answers anything about it, so a client finds it there.
    #[error("the daemon's store holds no project {0}")]
    NotHosted(Uuid),
    /// The store holds several records of one project, which only a fault could have made: which
    /// of them the project's records name cannot be guessed.
    #[error("the daemon's store holds {} records of project {uuid}: {}", .records.len(), ids(.records))]
    Duplicated { uuid: Uuid, records: Vec<EntityId> },
    /// A record naming one project was to be made in another project's graph.
    #[error("a record of project {named} was to be made in the graph of project {bound}")]
    OtherProject { named: EntityId, bound: EntityId },
    /// A record of another project, such as a relation another project made that points at one of
    /// this project's records, was to be changed in this project's graph, which changes only its
    /// own project's records, so that what a command writes is attributed to its caller in the
    /// project it runs in: a command that acts on the record runs in the record's project. Only a
    /// task's move to another project takes a record of another project in
    /// ([`ProjectTransaction::take_in`]), and only the move of a principal session's principals to
    /// its key binds a principal of another project where it is
    /// ([`ProjectTransaction::rebind_of_any_project`]).
    #[error(
        "{} is a record of another project ({}), which only a command run in that project changes",
        .record.to_base64(),
        .project.to_base64()
    )]
    OfAnotherProject { record: EntityId, project: EntityId },
    /// A record read by its id through the graph of the project named `here`
    /// ([`ProjectGraph::get`]) is a record of the project named `project`: a command that acts on
    /// a record runs in the record's project, so a command whose record moved there while it ran
    /// ends with this, and runs there when it is run again.
    #[error("{} is a record of project `{project}`, not of `{here}`, whose graph read it by its id", .record.to_base64())]
    InAnotherProject { record: EntityId, project: String, here: String },
    /// A component was to be added to a record that carries it already
    /// ([`ProjectTransaction::add`]).
    #[error("the record carries `{label}` already")]
    AlreadyCarried { label: &'static str },
    #[error(transparent)]
    Retrieval(Box<RetrievalError>),
    #[error(transparent)]
    Mutation(Box<MutationError>),
    #[error(transparent)]
    Property(Box<PropertyAccessError>),
}

impl From<RetrievalError> for ProjectGraphError {
    fn from(e: RetrievalError) -> Self {
        ProjectGraphError::Retrieval(Box::new(e))
    }
}

impl From<MutationError> for ProjectGraphError {
    fn from(e: MutationError) -> Self {
        ProjectGraphError::Mutation(Box::new(e))
    }
}

impl From<PropertyAccessError> for ProjectGraphError {
    fn from(e: PropertyAccessError) -> Self {
        ProjectGraphError::Property(Box::new(e))
    }
}

impl From<PropertyError> for ProjectGraphError {
    fn from(e: PropertyError) -> Self {
        PropertyAccessError::from(e).into()
    }
}

fn ids(records: &[EntityId]) -> String {
    records.iter().map(EntityId::to_base64).collect::<Vec<_>>().join(", ")
}

/// `<field> <operator> <value>`, with the value a typed literal: a string literal compared with a
/// `Ref` field misses live updates (Ankurah issue #259).
fn comparing(field: &str, operator: ComparisonOperator, value: Value) -> Predicate<Parsed> {
    Predicate::Comparison {
        left: Box::new(Expr::Path(PathExpr::simple(field))),
        operator,
        right: Box::new(Expr::Literal(value)),
    }
}

/// `<field> = <value>` ([`comparing`]).
fn equals(field: &str, value: Value) -> Predicate<Parsed> {
    comparing(field, ComparisonOperator::Equal, value)
}

/// `<field> IN (<ids>)`, each id a typed literal, as [`comparing`] gives one; no id is among none,
/// since `IN ()` is no predicate the query language reads.
fn among(field: &str, ids: &BTreeSet<EntityId>) -> Predicate<Parsed> {
    if ids.is_empty() {
        return Predicate::False;
    }
    Predicate::Comparison {
        left: Box::new(Expr::Path(PathExpr::simple(field))),
        operator: ComparisonOperator::In,
        right: Box::new(Expr::ExprList(ids.iter().map(|id| Expr::Literal(Value::Ref(*id))).collect())),
    }
}

/// The values of the text `field` that start with `prefix`, an ASCII text: from `prefix` up to,
/// not including, the text whose last character is the one after `prefix`'s. The store compares
/// text by its bytes (SQLite's binary collation), as Ankurah does where it reads a predicate
/// itself, and in that order the texts that start with `prefix` are exactly those of that range.
fn starting(field: &str, prefix: &str) -> Predicate<Parsed> {
    let Some((&last, rest)) = prefix.as_bytes().split_last() else { return Predicate::True };
    let rest = std::str::from_utf8(rest).expect("an ASCII text's bytes before its last are ASCII");
    let after = format!("{rest}{}", char::from(last + 1));
    let from = comparing(field, ComparisonOperator::GreaterThanOrEqual, Value::String(prefix.to_string()));
    let before = comparing(field, ComparisonOperator::LessThan, Value::String(after));
    Predicate::And(Box::new(from), Box::new(before))
}

/// The records whose id starts with `prefix`, the start of an id someone typed, read as one range
/// of ids ([`EntityId::base64_prefix_range`]), and the records `formerly`, which the former ids that
/// start with it name.
fn named_by_start(prefix: &str, formerly: &[EntityId]) -> Selection<Parsed> {
    let started = match EntityId::base64_prefix_range(prefix) {
        Ok(ids) => Predicate::And(
            Box::new(comparing("id", ComparisonOperator::GreaterThanOrEqual, Value::Ref(*ids.start()))),
            Box::new(comparing("id", ComparisonOperator::LessThanOrEqual, Value::Ref(*ids.end()))),
        ),
        // A character outside an id's alphabet, more characters than an id has, or a 43rd character
        // no id ends in: no id starts so.
        Err(_) => Predicate::False,
    };
    let named = formerly
        .iter()
        .fold(started, |any, record| Predicate::Or(Box::new(any), Box::new(equals("id", Value::Ref(*record)))));
    selecting(named)
}

/// Every record a selection with this predicate is made from.
fn selecting(predicate: Predicate<Parsed>) -> Selection<Parsed> {
    Selection { predicate, order_by: None, limit: None }
}

/// The relations whose `end` (`from_id` or `to_id`) is `id`, of `kind` when one is given.
fn touching(end: &str, id: EntityId, kind: Option<RelationKind>) -> Selection<Parsed> {
    let at = equals(end, Value::Ref(id));
    selecting(match kind {
        Some(kind) => Predicate::And(Box::new(at), Box::new(equals("kind", Value::String(kind.to_string())))),
        None => at,
    })
}

/// The tasks assigned to `principal` that are not done, cancelled or rejected, of every project:
/// what [`ProjectGraph::unfinished_tasks_assigned_to`] reads, and its live form.
fn unfinished_tasks_assigned_to(principal: EntityId) -> anyhow::Result<Selection<Parsed>> {
    with_id("assignee = ? AND status != 'done' AND status != 'cancelled' AND status != 'rejected'", principal)
}

/// The tasks assigned to any of `principals` that are not done, cancelled or rejected, of every
/// project: what [`ProjectGraph::unfinished_tasks_assigned_to_any`] reads, and its live form.
fn unfinished_tasks_assigned_to_any(principals: &BTreeSet<EntityId>) -> anyhow::Result<Selection<Parsed>> {
    // `IN` is no range of an index, so an engine that evaluates a predicate row by row, as the
    // browser's does, weighs every task it holds, and a task assigned to no one lacks `assignee`:
    // guarded by IS NOT NULL for Ankurah task g5M3ZVqe, as `open_questions_by` is.
    let unfinished = "status != 'done' AND status != 'cancelled' AND status != 'rejected' AND assignee IS NOT NULL";
    let assigned =
        Predicate::And(Box::new(with_ids(unfinished, &[])?.predicate), Box::new(among("assignee", principals)));
    Ok(selecting(assigned))
}

/// The open messages `principal` wrote that ask someone, or no one in particular, of every project.
fn open_questions_by(principal: EntityId) -> anyhow::Result<Selection<Parsed>> {
    // The browser's IndexedDB engine fails a whole fetch on a row that lacks a property or a JSON
    // path the predicate compares, where SQLite skips the row (Ankurah task g5M3ZVqe), so each
    // comparison of one a row may lack is guarded by IS NOT NULL, which selects the same rows; the
    // guard goes once fwd's pin has the fix.
    let asking = format!(
        "author = ? AND status = '{}' AND (context.to IS NOT NULL OR (context.{ASKS_KEY} IS NOT NULL AND context.{ASKS_KEY} = '{ASKS_PROJECT}'))",
        MessageStatus::Active
    );
    with_id(&asking, principal)
}

/// The open messages that ask `principal` by its id, of every project.
fn open_questions_to(principal: EntityId) -> anyhow::Result<Selection<Parsed>> {
    // Guarded by IS NOT NULL for Ankurah task g5M3ZVqe, as `open_questions_by` is.
    let asking = format!("status = '{}' AND context.to IS NOT NULL AND context.to = ?", MessageStatus::Active);
    with_string(&asking, &principal.to_base64())
}

/// The messages that reply to `message` or are of the thread it opens, of every project.
fn answers_to(message: EntityId) -> anyhow::Result<Selection<Parsed>> {
    // Guarded by IS NOT NULL for Ankurah task g5M3ZVqe, as `open_questions_by` is: a message that
    // opens a thread has neither.
    with_ids("(reply_to IS NOT NULL AND reply_to = ?) OR (thread IS NOT NULL AND thread = ?)", &[message, message])
}

/// The one record that `kept`, what is kept of one former id, names now: none for nothing kept, and
/// none where two name different records, which would be a guess.
fn one_record(kept: &[FormerIdView]) -> Result<Option<EntityId>, PropertyAccessError> {
    let mut named = kept.iter().map(|f| f.record());
    let Some(first) = named.next().transpose()? else { return Ok(None) };
    for other in named {
        if other? != first {
            return Ok(None);
        }
    }
    Ok(Some(first))
}

/// None for a record the node does not hold, or holds as a record of another kind.
fn absent<T>(read: Result<T, RetrievalError>) -> Result<Option<T>, RetrievalError> {
    match read {
        Ok(found) => Ok(Some(found)),
        Err(RetrievalError::EntityNotFound(_) | RetrievalError::MissingComponent { .. }) => Ok(None),
        Err(e) => Err(e),
    }
}

/// A collaborative text as a getter gives it, an empty one for an empty text: one made empty has no
/// stored value, which its getter says is missing, and for prose that means empty, not absent.
pub fn text(read: Result<String, PropertyAccessError>) -> Result<String, PropertyAccessError> {
    match read {
        Err(PropertyAccessError::Property(PropertyError::Missing)) => Ok(String::new()),
        read => read,
    }
}

/// One project's records in the daemon's node: every read and write of fwd's operations.
#[derive(Clone)]
pub struct ProjectGraph {
    ctx: Context,
    project: EntityId,
    conversations_held: conversations::ConversationsHeld,
}

impl ProjectGraph {
    fn bound(ctx: Context, project: EntityId) -> ProjectGraph {
        ProjectGraph { ctx, project, conversations_held: Default::default() }
    }

    /// The graph of the project `project` is the record of, made from this one: it shares what
    /// this one knows of the node ([`conversations::ConversationsHeld`]).
    fn sibling(&self, project: EntityId) -> ProjectGraph {
        ProjectGraph { ctx: self.ctx.clone(), project, conversations_held: self.conversations_held.clone() }
    }

    /// The records of the project `uuid` names, of which there is one once the daemon hosts it.
    async fn records_of(ctx: &Context, uuid: Uuid) -> Result<Vec<ProjectView>, RetrievalError> {
        ctx.fetch::<Project>(equals("uuid", Value::String(uuid.to_string()))).await
    }

    /// The graph of the project `uuid` names, for a client of the daemon that hosts it.
    pub async fn open(ctx: Context, uuid: Uuid) -> Result<ProjectGraph, ProjectGraphError> {
        let found = Self::records_of(&ctx, uuid).await?;
        match found.as_slice() {
            [one] => Ok(Self::bound(ctx, one.id())),
            [] => Err(ProjectGraphError::NotHosted(uuid)),
            several => Err(ProjectGraphError::Duplicated { uuid, records: several.iter().map(View::id).collect() }),
        }
    }

    /// The graph of the project `uuid` names, for the daemon as it hosts the project: its record
    /// made when the store has none, and given `name`, the name the index has for it now.
    pub async fn ensure(ctx: Context, uuid: Uuid, name: &str) -> Result<ProjectGraph, ProjectGraphError> {
        let found = Self::records_of(&ctx, uuid).await?;
        let project = match found.as_slice() {
            [] => {
                let trx = ctx.begin();
                let made = trx.create(&Project { uuid: uuid.to_string(), name: name.to_string() }).await?.id();
                trx.commit().await?;
                made
            }
            [one] => {
                if one.name()? != name {
                    let trx = ctx.begin();
                    one.edit(&trx)?.name()?.set(&name.to_string())?;
                    trx.commit().await?;
                }
                one.id()
            }
            several => {
                return Err(ProjectGraphError::Duplicated { uuid, records: several.iter().map(View::id).collect() })
            }
        };
        Ok(Self::bound(ctx, project))
    }

    /// The project's record, for the `project` field of a record being made.
    pub fn project(&self) -> Ref<Project> {
        Ref::new(self.project)
    }

    /// Gives the project's record `name`, as `fwd project rename` renames the project in this
    /// machine's index while the daemon runs; a daemon that starts later takes the name from the
    /// index as it hosts the project ([`ProjectGraph::ensure`]).
    pub async fn rename(&self, name: &str) -> Result<(), ProjectGraphError> {
        let record = self.ctx.get::<Project>(self.project).await?;
        let trx = self.ctx.begin();
        record.edit(&trx)?.name()?.set(&name.to_string())?;
        Ok(trx.commit().await?)
    }

    /// `args` narrowed to the project's records.
    fn scoped(&self, args: MatchArgs<Parsed>) -> MatchArgs<Parsed> {
        let MatchArgs { selection, cache_policy } = args;
        let in_project = equals("project", Value::Ref(self.project));
        let predicate = Predicate::And(Box::new(in_project), Box::new(selection.predicate));
        MatchArgs { selection: Selection { predicate, ..selection }, cache_policy }
    }

    /// Every record of the project's.
    fn everything(&self) -> Selection<Parsed> {
        selecting(equals("project", Value::Ref(self.project)))
    }

    /// The project's records that `args` selects, each read as `R`: the view that names its
    /// project, alone or beside the views of the record's other components, every one of which a
    /// record must carry to be selected.
    pub async fn fetch<R: RecordViews>(
        &self,
        args: impl TryInto<MatchArgs<Parsed>, Error = impl Into<RetrievalError>>,
    ) -> Result<Vec<R>, RetrievalError> {
        let args = args.try_into().map_err(Into::into)?;
        self.ctx.fetch::<R::Select>(self.scoped(args)).await
    }

    /// Every record of the project's read as `R`.
    pub async fn all<R: RecordViews>(&self) -> Result<Vec<R>, RetrievalError> {
        self.ctx.fetch::<R::Select>(self.everything()).await
    }

    /// A live query on the project's records that `args` selects, read as `R`.
    pub fn query<R: RecordViews>(
        &self,
        args: impl TryInto<MatchArgs<Parsed>, Error = impl Into<RetrievalError>>,
    ) -> Result<LiveQuery<R>, RetrievalError> {
        let args = args.try_into().map_err(Into::into)?;
        self.ctx.query::<R::Select>(self.scoped(args))
    }

    /// A live query on every record of the project's read as `R`.
    pub fn query_all<R: RecordViews>(&self) -> Result<LiveQuery<R>, RetrievalError> {
        self.ctx.query::<R::Select>(self.everything())
    }

    /// The project's record `id`, read as `R`. A record of another project is refused, naming
    /// that project ([`ProjectGraphError::InAnotherProject`]): a command that acts on a record of
    /// another project runs in that project's graph, and an id a record holds is followed
    /// ([`ProjectGraph::follow`]). That is so of one that lacks a component `R` names too, as a
    /// quotation read as an intention does: whose a record is, is said before what it lacks. It is
    /// told by the view that names the project ([`RecordViews::own`]), so another project's record
    /// that lacks that one, as a task read as an intention does, is not found. A record that names a
    /// project the node holds no record of is not found here, as an id that names nothing is not,
    /// nor is one of this project's that lacks a component `R` names.
    pub async fn get<R: RecordViews>(&self, id: EntityId) -> Result<R, ProjectGraphError> {
        let read = match self.ctx.get::<R::Select>(id).await {
            // One read in every case but a refusal: only the record that lacks a component is asked
            // whose it is by a read of its own.
            Err(RetrievalError::MissingComponent { .. }) => {
                let own = self.ctx.get::<<R::Own as View>::Model>(id).await?;
                self.refuse_in_another_project(&own).await?;
                return Err(RetrievalError::EntityNotFound(id).into());
            }
            read => read?,
        };
        self.refuse_in_another_project(read.own()).await?;
        Ok(read)
    }

    /// Refuses a record of another project, as [`ProjectGraph::get`] says.
    async fn refuse_in_another_project(&self, own: &impl InProjectView) -> Result<(), ProjectGraphError> {
        let project = own.project_id()?;
        if project == self.project {
            return Ok(());
        }
        match self.whose(project).await? {
            Some(Whose::Other(there)) => {
                let here = self.ctx.get::<Project>(self.project).await?;
                Err(ProjectGraphError::InAnotherProject { record: own.id(), project: there.name, here: here.name()? })
            }
            Some(Whose::This) | None => Err(RetrievalError::EntityNotFound(own.id()).into()),
        }
    }

    /// The relations from the record `from`, of `kind` when one is given, whichever project made
    /// them: a record's relations show on it wherever they were made (D176).
    pub async fn relations_from(
        &self,
        from: EntityId,
        kind: Option<RelationKind>,
    ) -> Result<Vec<RelationView>, RetrievalError> {
        self.ctx.fetch::<Relation>(touching("from_id", from, kind)).await
    }

    /// The relations to the record `to`, of `kind` when one is given, whichever project made them:
    /// a relation another project made that points at one of this project's records shows on that
    /// record (D176).
    pub async fn relations_to(
        &self,
        to: EntityId,
        kind: Option<RelationKind>,
    ) -> Result<Vec<RelationView>, RetrievalError> {
        self.ctx.fetch::<Relation>(touching("to_id", to, kind)).await
    }

    /// A live query on what [`ProjectGraph::relations_to`] reads.
    pub fn query_relations_to(
        &self,
        to: EntityId,
        kind: Option<RelationKind>,
    ) -> Result<LiveQuery<RelationView>, RetrievalError> {
        self.ctx.query::<Relation>(touching("to_id", to, kind))
    }

    /// The messages whose `field`, one of the fields that say what a message is about (`task`,
    /// `anchor`, `scope`, `decision`) or which thread it is in (`thread`, `reply_to`), holds the
    /// record `about`, whichever project wrote them: a message about a record is a connection to it,
    /// as a relation is, so it shows on the record wherever it was written (D176).
    pub async fn messages_about(&self, field: &str, about: EntityId) -> Result<Vec<MessageView>, RetrievalError> {
        self.ctx.fetch::<Message>(selecting(equals(field, Value::Ref(about)))).await
    }

    /// The relation `id`, whichever project made it, as a record's relations hold it
    /// ([`ProjectGraph::relations_from`]): a command that changes it runs in the project that made
    /// it.
    pub async fn relation(&self, id: EntityId) -> Result<RelationView, RetrievalError> {
        self.ctx.get::<Relation>(id).await
    }

    /// The graph of the project `record` is in: this project's graph for one of its records, else
    /// that project's. A rule about a record reached by following an id, such as who triages the
    /// scope a task is worked in, is read among that record's project's principals, and what tells
    /// a principal of another project is written in that project, where its inbox lists it.
    pub fn graph_of<V: InProjectView>(&self, record: &V) -> Result<ProjectGraph, PropertyAccessError> {
        Ok(self.sibling(record.project_id()?))
    }

    /// Whether `record` is one of this project's, which this graph's transactions change.
    pub fn owns<V: InProjectView>(&self, record: &V) -> bool {
        record.project_id().is_ok_and(|project| project == self.project)
    }

    /// The project whose record is `project`, as a reader names it; none when the store has no
    /// such record.
    async fn whose(&self, project: EntityId) -> Result<Option<Whose>, ProjectGraphError> {
        if project == self.project {
            return Ok(Some(Whose::This));
        }
        let Some(p) = absent(self.ctx.get::<Project>(project).await)? else { return Ok(None) };
        Ok(Some(Whose::Other(ProjectRecord::of(&p)?)))
    }

    /// Every project of the node, by its record, UUID and name: where a task may be moved
    /// (`task_move`). A project is no project's record, so this lists no project's records.
    pub async fn projects(&self) -> Result<Vec<ProjectRecord>, ProjectGraphError> {
        let every = self.ctx.fetch::<Project>(selecting(Predicate::True)).await?;
        Ok(every.iter().map(ProjectRecord::of).collect::<Result<_, _>>()?)
    }

    /// The graph of the project `project` is the record of, which a record moved there joins.
    pub fn graph_of_project(&self, project: &ProjectRecord) -> ProjectGraph {
        self.sibling(project.record)
    }

    /// The record of this graph's project, as [`ProjectGraph::projects`] lists it.
    pub fn record(&self) -> EntityId {
        self.project
    }

    /// The record that `id`, an id a record had before it was renumbered, names now, in whichever
    /// project keeps that former id (`former_ids`); none when no project keeps it, or when the
    /// projects that keep it name different records, which would be a guess.
    async fn renumbered(&self, id: EntityId) -> Result<Option<EntityId>, ProjectGraphError> {
        let kept = self.ctx.fetch::<FormerId>(selecting(equals("former", Value::String(id.to_base64())))).await?;
        Ok(one_record(&kept)?)
    }

    /// The record that `id`, which may be an id a record had before it was renumbered, names now, for
    /// a page that shows this project and meets the id in its address or in a text: the one the
    /// project's own former ids name, and, where the project keeps no such former id, the one those
    /// of the other projects do, since an id names a record of any project (D181). None when no
    /// project keeps it, or when those that decide name different records, which would be a guess.
    /// One read answers for every project ([`ProjectGraph::former_ids_starting`]), so that an id the
    /// project keeps no former id for, as the present id of another project's record is, costs no
    /// second one. It selects one range of the ids' text, in which a whole id stands alone.
    pub async fn record_formerly(&self, id: EntityId) -> Result<Option<EntityId>, ProjectGraphError> {
        let kept = self.former_ids_starting(&id.to_base64()).await?;
        let (own, others): (Vec<FormerIdView>, Vec<FormerIdView>) = kept.into_iter().partition(|f| self.owns(f));
        Ok(one_record(if own.is_empty() { &others } else { &own })?)
    }

    /// The record `id` that a record holds, read as `R` wherever in the node it is, with its
    /// project, which a reader names beside it: an id a record holds is followed, never declined
    /// for being another project's (D176). An id the record had before it was renumbered, which a
    /// relation or a text written before then holds, names the record it has now. Nothing of the
    /// record is copied into the record that holds the id. A record the node does not hold as
    /// `R`, one that lacks a component `R` names among them, is [`Followed::NotHeld`], which a
    /// reader shows as a record that cannot be followed here, never as an error or a guess.
    pub async fn follow<R: RecordViews>(&self, id: EntityId) -> Result<Followed<R>, ProjectGraphError> {
        let found: Option<R> = match absent(self.ctx.get::<R::Select>(id).await)? {
            Some(read) => Some(read),
            None => match self.renumbered(id).await? {
                Some(record) => absent(self.ctx.get::<R::Select>(record).await)?,
                None => None,
            },
        };
        let Some(read) = found else { return Ok(Followed::NotHeld) };
        Ok(match self.whose(read.own().project_id()?).await? {
            Some(project) => Followed::Held { record: read.own().id(), project, found: read },
            None => Followed::NotHeld,
        })
    }

    /// The record `id` that a record holds, of whichever kind it is, as [`ProjectGraph::follow`]
    /// reads it: what a reader needs to name it and to judge a dependency on it.
    pub async fn follow_any(&self, id: EntityId) -> Result<Followed<Referent>, ProjectGraphError> {
        let found = match self.referent(id).await? {
            Some(found) => Some(found),
            None => match self.renumbered(id).await? {
                Some(record) => self.referent(record).await?,
                None => None,
            },
        };
        let Some((record, project, referent)) = found else { return Ok(Followed::NotHeld) };
        Ok(match self.whose(project).await? {
            Some(project) => Followed::Held { record, project, found: referent },
            None => Followed::NotHeld,
        })
    }

    /// The record `id` wherever in the node it is, its project and what [`Referent`] keeps of it;
    /// none when the node holds no record of a kind a reference names.
    async fn referent(&self, id: EntityId) -> Result<Option<(EntityId, EntityId, Referent)>, ProjectGraphError> {
        let at = |project: Result<EntityId, PropertyAccessError>, referent| Ok(Some((id, project?, referent)));
        if let Some(t) = absent(self.ctx.get::<Task>(id).await)? {
            return at(t.project_id(), Referent::Task { title: t.title()?, status: t.status()? });
        }
        if let Some(d) = absent(self.ctx.get::<Decision>(id).await)? {
            let referent = Referent::Decision { number: d.number()?, title: d.title()?, status: d.status()? };
            return at(d.project_id(), referent);
        }
        if let Some(s) = absent(self.ctx.get::<Scope>(id).await)? {
            return at(s.project_id(), Referent::Scope { title: s.title()?, status: s.status()? });
        }
        if let Some(m) = absent(self.ctx.get::<Message>(id).await)? {
            let words = crate::reason::first_words(&text(m.content())?, crate::reason::NAME_WORDS);
            return at(m.project_id(), Referent::Message { words, status: m.status()? });
        }
        if let Some(a) = absent(self.ctx.get::<CodeAnchor>(id).await)? {
            let lines = if a.whole_file()?.unwrap_or(false) { None } else { Some((a.start_line()?, a.end_line()?)) };
            return at(a.project_id(), Referent::Anchor { path: a.path()?, lines });
        }
        if let Some(p) = absent(self.ctx.get::<Principal>(id).await)? {
            return at(p.project_id(), Referent::Principal { handle: p.handle()? });
        }
        if let Some(r) = absent(self.ctx.get::<Relation>(id).await)? {
            return at(r.project_id(), Referent::Relation { kind: r.kind()? });
        }
        // Read with the placement that names its project: one no project placed is no record of fwd's.
        if let Some((placement, (_, title))) = absent(self.ctx.get::<(Placement, (Intention, Title))>(id).await)? {
            return at(placement.project_id(), Referent::Intention(title));
        }
        Ok(None)
    }

    /// The id of each of the project's records read as `R` whose id starts with `prefix`, the
    /// start of an id someone typed, or which is one of `formerly`, the records the former ids that
    /// start with it name: what the resolver looks for the typed id among first.
    pub async fn ids_starting<R: RecordViews>(
        &self,
        prefix: &str,
        formerly: &[EntityId],
    ) -> Result<Vec<EntityId>, RetrievalError> {
        let found: Vec<R> = self.fetch(named_by_start(prefix, formerly)).await?;
        Ok(found.iter().map(|read| read.own().id()).collect())
    }

    /// The id of each record read as `R` in the node whose id starts with `prefix`, or which is
    /// one of `formerly`, as [`ProjectGraph::ids_starting`] reads the project's, with the record of
    /// the project it is in: what an id someone types may name, since a typed id names a record of
    /// any project (D181). Only the command line's resolver reads it; no screen or list shows it.
    pub async fn ids_in_every_project<R: RecordViews>(
        &self,
        prefix: &str,
        formerly: &[EntityId],
    ) -> Result<Vec<(EntityId, EntityId)>, ProjectGraphError> {
        let every: Vec<R> = self.ctx.fetch::<R::Select>(named_by_start(prefix, formerly)).await?;
        Ok(every
            .iter()
            .map(|read| Ok((read.own().id(), read.own().project_id()?)))
            .collect::<Result<_, PropertyAccessError>>()?)
    }

    /// The former ids of each of `records`, of whichever project keeps them: what a record moved
    /// to another project takes with it, so that what cited it by an id it had still finds it
    /// there (`task_move`).
    pub async fn former_ids_of(&self, records: &[EntityId]) -> Result<Vec<FormerIdView>, RetrievalError> {
        let mut each = records.iter().map(|id| equals("record", Value::Ref(*id)));
        let Some(first) = each.next() else { return Ok(Vec::new()) };
        let any = each.fold(first, |any, one| Predicate::Or(Box::new(any), Box::new(one)));
        self.ctx.fetch::<FormerId>(selecting(any)).await
    }

    /// The former ids, of every project, that start with `prefix`, the start of an id someone
    /// typed: the former ids it may name, read as one range of their text ([`starting`]) rather
    /// than every former id the node keeps, which are tens of thousands.
    pub async fn former_ids_starting(&self, prefix: &str) -> Result<Vec<FormerIdView>, RetrievalError> {
        // An id's text is ASCII, so no former id starts with any other character.
        if !prefix.is_ascii() {
            return Ok(Vec::new());
        }
        self.ctx.fetch::<FormerId>(selecting(starting("former", prefix))).await
    }

    /// The project's own former ids that start with `prefix`, read as
    /// [`ProjectGraph::former_ids_starting`] reads every project's: what a name that is its
    /// project's own, a principal's, may name by a former id.
    pub async fn own_former_ids_starting(&self, prefix: &str) -> Result<Vec<FormerIdView>, RetrievalError> {
        if !prefix.is_ascii() {
            return Ok(Vec::new());
        }
        self.fetch(selecting(starting("former", prefix))).await
    }

    /// The tasks assigned to `principal` that are not done, cancelled or rejected, of every
    /// project: a task moved to another project keeps its assignee.
    pub async fn unfinished_tasks_assigned_to(&self, principal: EntityId) -> anyhow::Result<Vec<TaskView>> {
        Ok(self.ctx.fetch::<Task>(unfinished_tasks_assigned_to(principal)?).await?)
    }

    /// The tasks assigned to any of `principals` that are not done, cancelled or rejected, of every
    /// project, read at once however many the principals are; none for no principal.
    pub async fn unfinished_tasks_assigned_to_any(
        &self,
        principals: &BTreeSet<EntityId>,
    ) -> anyhow::Result<Vec<TaskView>> {
        if principals.is_empty() {
            return Ok(Vec::new());
        }
        Ok(self.ctx.fetch::<Task>(unfinished_tasks_assigned_to_any(principals)?).await?)
    }

    /// The open messages `principal` wrote that ask someone, or no one in particular, of every
    /// project: a message moved with its task keeps its author.
    pub async fn open_questions_by(&self, principal: EntityId) -> anyhow::Result<Vec<MessageView>> {
        Ok(self.ctx.fetch::<Message>(open_questions_by(principal)?).await?)
    }

    /// The open messages that ask `principal` by its id, of every project: a message moved with its
    /// task keeps its addressee.
    pub async fn open_questions_to(&self, principal: EntityId) -> anyhow::Result<Vec<MessageView>> {
        Ok(self.ctx.fetch::<Message>(open_questions_to(principal)?).await?)
    }

    /// The messages that answer `message` in its thread, whichever project wrote them: those that
    /// reply to it, and those of the thread it opens. A question asked of the person has been
    /// answered once one of these is theirs (`session_view`), as the page's Waiting on you counts it.
    pub async fn answers_to(&self, message: EntityId) -> anyhow::Result<Vec<MessageView>> {
        Ok(self.ctx.fetch::<Message>(answers_to(message)?).await?)
    }

    /// The project of each of `projects`, project records as [`ProjectGraph::ids_in_every_project`]
    /// gives them, as a reader names it; one the store has no record of is left out.
    pub async fn projects_named(&self, projects: &[EntityId]) -> Result<Vec<(EntityId, Whose)>, ProjectGraphError> {
        let mut out = Vec::with_capacity(projects.len());
        for project in projects {
            if let Some(whose) = self.whose(*project).await? {
                out.push((*project, whose));
            }
        }
        Ok(out)
    }

    /// A transaction that makes and edits the project's records alone, but for the two writes
    /// [`ProjectTransaction`] names.
    pub fn begin(&self) -> ProjectTransaction {
        ProjectTransaction { trx: self.ctx.begin(), ctx: self.ctx.clone(), project: self.project }
    }
}

/// Every project's records in the daemon's node, as the one service that answers to a change in
/// any project reads them: routing, which tells whoever a change concerns (D177). It hears every
/// project's records through standing queries that name no project, so a record whose project
/// changes stays in them, and it routes each change by the rules of the record's own project,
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
        self.ctx.fetch::<R::Select>(selecting(Predicate::True)).await
    }

    /// A live query on every record in the node read as `R`, of whichever project: a record
    /// whose project changes is an update in it, never a record that leaves and another that
    /// arrives.
    pub fn query_all<R: RecordViews>(&self) -> Result<LiveQuery<R>, RetrievalError> {
        self.ctx.query::<R::Select>(selecting(Predicate::True))
    }

    /// The graph of the project `record` is in, by whose rules a change to it is routed.
    pub fn graph_of<V: InProjectView>(&self, record: &V) -> Result<ProjectGraph, PropertyAccessError> {
        Ok(ProjectGraph::bound(self.ctx.clone(), record.project_id()?))
    }

    /// The graph of every project the node holds a record of.
    pub async fn projects(&self) -> Result<Vec<ProjectGraph>, RetrievalError> {
        let every = self.ctx.fetch::<Project>(selecting(Predicate::True)).await?;
        Ok(every.iter().map(|p| ProjectGraph::bound(self.ctx.clone(), p.id())).collect())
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
    pub fn query_messages_about(&self, field: &str, about: EntityId) -> Result<LiveQuery<MessageView>, RetrievalError> {
        self.ctx.query::<Message>(selecting(equals(field, Value::Ref(about))))
    }

    /// A live query on every project of the node: the names by which a page names a record of
    /// another project beside it. A project is no project's record, so this lists no project's
    /// records.
    pub fn query_projects(&self) -> Result<LiveQuery<ProjectView>, RetrievalError> {
        self.ctx.query::<Project>(selecting(Predicate::True))
    }
}

/// The live forms of the reads of what an agent holds, each given one principal's id, several
/// principals' or one message's, and building its own selection, as the reads do, and of the
/// following of an id one of its records holds: what a view that follows a working set listens to,
/// to read it again when one of them changes (`live_read`).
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
    pub fn query_open_questions_by(&self, principal: EntityId) -> anyhow::Result<LiveQuery<MessageView>> {
        Ok(self.ctx.query::<Message>(open_questions_by(principal)?)?)
    }

    /// A live query on what [`ProjectGraph::open_questions_to`] reads.
    pub fn query_open_questions_to(&self, principal: EntityId) -> anyhow::Result<LiveQuery<MessageView>> {
        Ok(self.ctx.query::<Message>(open_questions_to(principal)?)?)
    }

    /// A live query on what [`ProjectGraph::answers_to`] reads.
    pub fn query_answers_to(&self, message: EntityId) -> anyhow::Result<LiveQuery<MessageView>> {
        Ok(self.ctx.query::<Message>(answers_to(message)?)?)
    }

    /// A live query on the record `id` read as `R`, wherever it is: the live form of following
    /// an id a record holds ([`ProjectGraph::follow`]), which tells of each change to the record
    /// the id names, in whichever of its components, its move to another project among them. An
    /// id the node holds no record of as `R` gives it no result.
    pub fn query_followed<R: RecordViews>(&self, id: EntityId) -> Result<LiveQuery<R>, RetrievalError> {
        self.ctx.query::<R::Select>(selecting(equals("id", Value::Ref(id))))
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

/// A record that another record holds the id of, as [`ProjectGraph::follow`] found it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Followed<T> {
    /// The node holds it: its id now (another than the id followed where that was one it had
    /// before it was renumbered), the project it is a record of, and the record.
    Held { record: EntityId, project: Whose, found: T },
    /// The node holds no such record: a reader shows it as a record that cannot be followed here.
    NotHeld,
}

/// The project a record is in, as a reader of another project's graph names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Whose {
    /// The project of the graph that read it.
    This,
    /// Another project, which a reader names beside the record.
    Other(ProjectRecord),
}

/// A project of the node: its record, the UUID the index and the daemon's routes name it by, and
/// its name.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProjectRecord {
    pub record: EntityId,
    pub uuid: Uuid,
    pub name: String,
}

impl ProjectRecord {
    /// The project `view` shows.
    pub fn of(view: &ProjectView) -> Result<ProjectRecord, PropertyAccessError> {
        let text = view.uuid()?;
        let uuid =
            text.parse().map_err(|_| PropertyError::InvalidValue { value: text, ty: "a project's UUID".into() })?;
        Ok(ProjectRecord { record: view.id(), uuid, name: view.name()? })
    }
}

/// What a reader needs of a record another record refers to, by its kind: what names it, and
/// what a dependency on it is judged by.
#[derive(Debug, Clone, PartialEq)]
pub enum Referent {
    Task {
        title: String,
        status: TaskStatus,
    },
    /// A decision, whose number is its own project's (`D12` there), so a reader of another
    /// project names that project beside it.
    Decision {
        number: i64,
        title: String,
        status: DecisionStatus,
    },
    Scope {
        title: String,
        status: ScopeStatus,
    },
    /// A message, by its first words.
    Message {
        words: String,
        status: MessageStatus,
    },
    /// A highlight, by its path and its lines (0-based, end exclusive), none for a whole file.
    Anchor {
        path: String,
        lines: Option<(i64, i64)>,
    },
    Principal {
        handle: String,
    },
    Relation {
        kind: RelationKind,
    },
    /// An intention, by the view of its title, which a reader reads where it names it.
    Intention(TitleView),
}

/// A transaction in one project's graph: it makes only records that name the project, and edits
/// only the project's records, but for the two writes that reach a record of another project
/// ([`ProjectTransaction::take_in`], [`ProjectTransaction::rebind_of_any_project`]).
pub struct ProjectTransaction {
    trx: Transaction,
    /// The context the transaction began on, which binds a component before a record is changed
    /// through it ([`ProjectTransaction::edit_part`]).
    ctx: Context,
    project: EntityId,
}

impl ProjectTransaction {
    /// The project's record, for the `project` field of a record being made.
    pub fn project(&self) -> Ref<Project> {
        Ref::new(self.project)
    }

    /// Makes a record of `record`: one component that names its project, or a flat tuple of the
    /// record's components whose first does ([`NewRecord`]), which must be the transaction's project.
    /// The record's components are made in one event, and what it gives back changes each of them
    /// further in this transaction, in the order they were given.
    pub async fn create<R: NewRecord>(&self, record: &R) -> Result<R::Mutables<'_>, ProjectGraphError> {
        let named = record.project_ref().id().map_err(PropertyError::from)?;
        if named != self.project {
            return Err(ProjectGraphError::OtherProject { named, bound: self.project });
        }
        Ok(self.trx.create(record).await?)
    }

    /// Takes the record `view` shows into the transaction's project, from whichever project it is
    /// in, and gives it to change further in this transaction: the one write that changes a
    /// record's project, which a task's move to another project makes for the task and what
    /// belongs to it (`task_move`), so that what one project grouped another groups, every id that
    /// names the record naming it still. A record of the project already is taken as it is. Every
    /// other change to a record of another project is refused ([`ProjectTransaction::edit`]), but
    /// the one [`ProjectTransaction::rebind_of_any_project`] makes.
    #[cfg(feature = "native")]
    pub(crate) fn take_in<'rec, 'trx: 'rec, V: InProjectView>(
        &'trx self,
        view: &V,
    ) -> Result<MutableBorrow<'rec, <V::Model as Component>::Mutable>, ProjectGraphError> {
        let taken = self.trx.edit::<V::Model>(view.entity())?;
        V::name_project(&taken, &Ref::new(self.project))?;
        Ok(taken)
    }

    /// Binds the principal `principal`, of whichever project, to `subject`, in this transaction,
    /// and leaves it in its project: an exception to the rule that a transaction changes its own
    /// project's records alone ([`ProjectTransaction::edit`] refuses a record of another project),
    /// the only one beside [`ProjectTransaction::take_in`], made for one write, the move of a
    /// principal session's principals to its key at the first command that carries a conversation
    /// of the session with the key (`session_key::Recording::write`). A session's agents act in
    /// several projects, and their principals move to its key together with the records of its
    /// conversations, or not at all: where each project's move is a transaction of its own, a
    /// command cut off between two of them leaves a principal bound under a key that no record
    /// names, and nothing then leads from that principal to the conversation it was bound under.
    /// Nothing else may use it, and it changes the principal's subject alone.
    pub(crate) fn rebind_of_any_project(
        &self,
        principal: &PrincipalView,
        subject: &str,
    ) -> Result<(), ProjectGraphError> {
        self.trx.edit::<Principal>(principal.entity())?.subject()?.set(&Some(subject.to_string()))?;
        Ok(())
    }

    /// The record `view` shows, to change in this transaction through the component that names
    /// its project. A record of another project is refused
    /// ([`ProjectGraphError::OfAnotherProject`]).
    pub fn edit<'rec, 'trx: 'rec, V: InProjectView>(
        &'trx self,
        view: &V,
    ) -> Result<MutableBorrow<'rec, <V::Model as Component>::Mutable>, ProjectGraphError> {
        self.refuse_of_another_project(view)?;
        Ok(self.trx.edit::<V::Model>(view.entity())?)
    }

    /// The component `C` of the record `own` shows, to change in this transaction: a component
    /// other than the one that names the record's project is reached through the view that names
    /// it, which is checked, and the record changed is that view's own, so that no view of another
    /// record can stand in. A record of another project is refused as [`ProjectTransaction::edit`]
    /// refuses it, before anything is staged, and a component the record does not carry is not
    /// there to change (`RetrievalError::MissingComponent`). It waits, where `edit` does not: what
    /// the store lacks of `C`'s declaration, as a store an older build made lacks a property added
    /// since, is registered first, where the edit alone would refuse the record
    /// (`RetrievalError::UnboundDeclaration`).
    pub async fn edit_part<'rec, 'trx: 'rec, C: Component>(
        &'trx self,
        own: &impl InProjectView,
    ) -> Result<MutableBorrow<'rec, C::Mutable>, ProjectGraphError> {
        self.refuse_of_another_project(own)?;
        self.ctx.resolve_model_id::<C>().await.map_err(RetrievalError::from)?;
        Ok(self.trx.edit::<C>(own.entity())?)
    }

    /// Refuses a record of another project.
    fn refuse_of_another_project(&self, view: &impl InProjectView) -> Result<(), ProjectGraphError> {
        match view.project_id()? {
            project if project == self.project => Ok(()),
            project => Err(ProjectGraphError::OfAnotherProject { record: view.id(), project }),
        }
    }

    pub async fn commit(self) -> Result<(), ProjectGraphError> {
        Ok(self.trx.commit().await?)
    }
}

#[cfg(test)]
mod tests {
    use super::{answers_to, open_questions_by, open_questions_to, unfinished_tasks_assigned_to_any};
    use crate::query::evaluate;
    use ankurah::{EntityId, Value};
    use std::collections::BTreeSet;

    /// The questions a principal asked, and those asked of it by its id, skip a message that lacks
    /// the paths they compare, as SQL skips it, where the browser's engine would fail the whole fetch
    /// (Ankurah task g5M3ZVqe); they keep one that asks someone or no one in particular.
    #[test]
    fn the_questions_by_and_to_a_principal_skip_a_message_without_the_paths_they_compare() {
        let principal = EntityId::from_bytes([1; 32]);
        let mine = || [("author", Value::Ref(principal)), ("status", Value::String("active".into()))];
        let reply = mine();
        let [author, status] = mine();
        let asking = [author.clone(), status.clone(), ("context.to", Value::String(principal.to_base64()))];
        let of_no_one = [author, status, ("context.asks", Value::String("project".into()))];
        let (by, to) =
            (open_questions_by(principal).expect("a selection"), open_questions_to(principal).expect("a selection"));
        assert_eq!((evaluate(&by, &reply), evaluate(&to, &reply)), (Ok(false), Ok(false)));
        assert_eq!((evaluate(&by, &asking), evaluate(&to, &asking)), (Ok(true), Ok(true)));
        assert_eq!((evaluate(&by, &of_no_one), evaluate(&to, &of_no_one)), (Ok(true), Ok(false)));
    }

    /// The unfinished tasks assigned to any of several principals skip a task assigned to no one,
    /// which lacks the property they compare, as SQL skips it, where the browser's engine would
    /// fail the whole fetch (Ankurah task g5M3ZVqe); they keep a task of any of the principals
    /// until it is finished, and none of another principal's.
    #[test]
    fn the_tasks_assigned_to_any_of_several_principals_skip_a_task_assigned_to_no_one() {
        let id = |n: u8| EntityId::from_bytes([n; 32]);
        let assigned = unfinished_tasks_assigned_to_any(&BTreeSet::from([id(1), id(2)])).expect("a selection");
        let status = |status: &str| ("status", Value::String(status.into()));
        assert_eq!(evaluate(&assigned, &[status("open")]), Ok(false), "assigned to no one");
        for principal in [id(1), id(2)] {
            let theirs = |at: &str| [status(at), ("assignee", Value::Ref(principal))];
            assert_eq!(evaluate(&assigned, &theirs("in_progress")), Ok(true));
            for finished in ["done", "cancelled", "rejected"] {
                assert_eq!(evaluate(&assigned, &theirs(finished)), Ok(false), "{finished}");
            }
        }
        assert_eq!(evaluate(&assigned, &[status("open"), ("assignee", Value::Ref(id(3)))]), Ok(false));
    }

    /// The answers in a question's thread skip a message that opens a thread, which has no
    /// `reply_to` and no `thread`, and keep a reply to the question and a later message of its thread
    /// (Ankurah task g5M3ZVqe).
    #[test]
    fn the_answers_to_a_question_skip_a_message_that_opens_a_thread() {
        let question = EntityId::from_bytes([2; 32]);
        let answers = answers_to(question).expect("a selection");
        let status = || ("status", Value::String("active".into()));
        assert_eq!(evaluate(&answers, &[status()]), Ok(false));
        assert_eq!(evaluate(&answers, &[status(), ("reply_to", Value::Ref(question))]), Ok(true));
        assert_eq!(evaluate(&answers, &[status(), ("thread", Value::Ref(question))]), Ok(true));
    }
}
