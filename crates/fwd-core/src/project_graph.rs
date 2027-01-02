//! One project's records in the node a daemon keeps for every project it hosts (docs/DECISIONS.md,
//! D135). Each record names its project (`model::Project`), and the project groups it with the
//! project's other records: "a project is just a grouping, and a mandatory filter term for listing
//! on any given screen, but it shouldn't cause relationships not to be rendered" (D176, Daniel,
//! 2026-11-12). This module holds the rule for which reads carry the project, so that no operation
//! decides it for itself:
//!
//! - Every list and every live query is one project's: [`ProjectGraph::fetch`], `all`, `all_in_parts`,
//!   `relations_of_kind`, `query` and `query_all` add the project to what they select, so a screen or a
//!   list shows one project's records. A record read by its id ([`ProjectGraph::get`]) is the
//!   project's, and a transaction ([`ProjectTransaction`]) makes and changes only the project's
//!   records, but for the two writes named below.
//! - What connects records is read wherever in the node it is. The relations that touch a record
//!   are read by that record's id ([`ProjectGraph::relations_from`], `relations_to`, `relation`),
//!   and so are the messages about it ([`ProjectGraph::messages_about`], and
//!   [`ProjectGraph::messages_about_any`] for several records together) and the notifications of a
//!   question ([`ProjectGraph::notifications_of_question`]), whichever project made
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
//! - The daemon's services hear every project's records, through [`NodeGraph`], whose standing
//!   queries name no project (D177), and nothing that lists or shows records reads through it. The
//!   routing service, one of them, routes each change through the graph of the record's own project
//!   ([`ProjectGraph::graph_of`]), so that each rule is read where its subject is and each
//!   notification is made in its recipient's project.
//! - What an agent holds is read wherever it now is, since a task moved to another project keeps
//!   its assignee, and its messages their authors and addressees (`task_move`): three reads, each
//!   given one principal's id and building its own selection here, find the tasks assigned to it
//!   ([`ProjectGraph::unfinished_tasks_assigned_to`]), the open questions it asked
//!   ([`ProjectGraph::open_questions_by`]) and those asked of it by its id
//!   ([`ProjectGraph::open_questions_to`]) in every project, each with its project, which the
//!   reader names beside it (`working_set`); a fourth, given several questions' ids, the answers in
//!   their threads ([`ProjectGraph::answers_to_any`]), wherever they were written (`session_view`); and a
//!   fifth, given several principals' ids, the unfinished tasks assigned to any of them
//!   ([`ProjectGraph::unfinished_tasks_assigned_to_any`]), which reads those of a session's retired
//!   principals at once, however many it has. Each has a live form that follows the same rule. The
//!   relations of one kind to any of several records are read in the same way
//!   ([`ProjectGraph::relations_to_any`]), and have a live form too: the memories attached to a
//!   session (`memories`). So are the relations from any of several, and the records several ids name
//!   (`by_ids`), for when a session last used what it holds (`last_uses`); and the relations of several kinds
//!   from any of several ([`ProjectGraph::relations_of_kinds_from_any`]), for what is active for it
//!   (`working_set::active`). No read takes a caller's selection across projects.
//! - Which principal session a Claude Code conversation belongs to is read wherever it was recorded
//!   ([`ProjectGraph::sessions_of_conversation`], `conversations`), since a session's agents act in
//!   several projects and the record names only the one its command ran in. So are the hours in which
//!   the session was at work (`active_hours`).
//!
//! - A page shows one project's lists from live queries that carry the project, and names what
//!   their records hold the ids of through live reads that carry none ([`ProjectGraph::follow_live`],
//!   [`ProjectGraph::relations_made_elsewhere_live`], [`ProjectGraph::query_messages_about`],
//!   [`ProjectGraph::query_projects`]): each holds what a reader names by id, so a record of another
//!   project is shown with its project and its conversation, and no list reads through them. An id
//!   that its records or its address hold from before a renumbering is looked for among the former
//!   ids of every project, of which the project's own decide
//!   ([`ProjectGraph::renumbered_own_first`]).
//!
//! - A record is read through the view of the component that names its project, alone or beside
//!   the views of its other components, by the same reads and under the same rule (`record`). Where
//!   none of a kind's own components names a project, as none of an intention's, a memory's or a
//!   message's does, the `Placement` component on the record's entity does (`model::Placement`), so a
//!   list reads the others with its `Placement` in one selection that carries the project, and one read
//!   by its id is the project's or followed into its own.
//!
//! - On a node that a server shares among people, a project made for one of them names its owner,
//!   and every record made in it names the same one (`ownership`). A project of a daemon's has none,
//!   and gives its records none.
//!
//! - A record changes project in one write alone, [`ProjectTransaction::take_in`], which a task's
//!   move to another project makes (`task_move`), and a record of another project is changed
//!   where it is in one other, [`ProjectTransaction::rebind_of_any_project`], which the move of a
//!   principal session's principals to its key makes (`session_key`); every other write of a
//!   project's graph makes and changes that project's records alone. The first leaves the record its
//!   owner, and is refused where the project it goes to has another; the second changes a principal's
//!   subject alone.
//!
//! - A transaction looks at each record it writes again as it is committed, since the borrows it gives
//!   out are the engine's own and can change any of a record's components
//!   ([`ProjectTransaction::commit`]).
//!
//! - A graph on a page whose node keeps nothing durable of its own can hold its writes to the page's
//!   connection to the node that keeps the records ([`ProjectGraph::with_write_gate`],
//!   `write_gate`).
//!
//! The Ankurah context the graph wraps never leaves this module, so an operation that left the
//! project out of a list would not compile. A record's project is read each time and never
//! remembered, so a record moved to another project leaves this graph's lists and live queries and
//! joins the other's.

use crate::messages::MessageParts;
use crate::model::*;
use crate::query::{selecting, starting, with_string};
use crate::routing::ADDRESSED_GIVES;
use ankurah::ankql::ast::{Parsed, Predicate, Selection};
use ankurah::component::Component;
use ankurah::error::{MutationError, RetrievalError};
use ankurah::property::{PropertyAccessError, PropertyError};
use ankurah::types::ComponentStructDescriptor;
use ankurah::{BaseComponent, Context, Entity, EntityId, MatchArgs, Ref, Value, View};
use ankurah_commons::cognition::IntentionView;
use ankurah_commons::messaging::{Message, MessageView};
use ankurah_commons::records::{Created, TitleView};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

mod active_hours;
mod by_ids;
mod conversations;
mod held;
mod in_parts;
mod live;
mod node;
mod ownership;
mod record;
mod selections;
mod transaction;
mod unread_value;
mod write_gate;

pub use in_parts::RECORDS_PER_READ;
pub use live::{LiveFollow, SelectedQuery};
pub use node::NodeGraph;
#[cfg(all(test, feature = "native"))]
pub(crate) use record::components_of_parts;
pub use record::{NewRecord, Parts, RecordViews};
pub use transaction::ProjectTransaction;
pub use unread_value::unread_value;

use ownership::Owner;
use selections::{
    among, answers_to_any, equals, named_by_start, open_questions_by, open_questions_to, relations_of_kinds_from_any,
    touching, unfinished_tasks_assigned_to, unfinished_tasks_assigned_to_any,
};
use write_gate::WriteGate;

/// The most ids one read of [`ProjectGraph::messages_about_any`], of [`ProjectGraph::answers_to_any`] or of
/// those in `by_ids` selects by. SQLite binds 32,766 values at most in one statement, and Ankurah's engine
/// binds one for each id a read selects by, each time it names it, and then, in a statement of its own, one
/// for each record found. This keeps the first far below that, however many ids a caller names; it bounds
/// nothing that is found, so a read whose ids have more records between them than that fails whole, as any
/// read of the engine's that finds so many records does.
pub const IDS_PER_READ: usize = 100;

/// A component whose records each name their project: seven of fwd's own of a project's work,
/// [`FormerId`], [`SessionConversation`], [`ActiveHour`], and [`Placement`], which places a record none of whose other
/// components names one. It is `Clone` as every [`NewRecord`] is.
pub trait InProject: Component + Clone {
    /// The project the record names.
    fn project_ref(&self) -> Ref<Project>;

    /// The project that the record `view` shows names.
    fn project_of(view: &Self::View) -> Result<EntityId, PropertyAccessError>;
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

            fn project_of(view: &$view) -> Result<EntityId, PropertyAccessError> {
                Ok(view.project()?.id().map_err(PropertyError::from)?)
            }
        }
        impl InProjectView for $view {
            fn project_id(&self) -> Result<EntityId, PropertyAccessError> {
                <$component>::project_of(self)
            }

            fn name_project(
                record: &<$component as Component>::Mutable,
                project: &Ref<Project>,
            ) -> Result<(), PropertyAccessError> {
                record.project()?.set(project)
            }
        }
    )*

    /// The components whose records each name their project, as a store's catalog describes them. The tool that
    /// carries a store over (crates/fwd-store-convert-0-10) has a list of its own, which its tests hold to this one.
    pub fn components_in_project() -> Vec<&'static ComponentStructDescriptor> {
        vec![$(<$component>::descriptor()),*]
    }
    };
}

in_project!(
    Principal => PrincipalView,
    Task => TaskView,
    Relation => RelationView,
    CodeAnchor => CodeAnchorView,
    Notification => NotificationView,
    Scope => ScopeView,
    Decision => DecisionView,
    FormerId => FormerIdView,
    SessionConversation => SessionConversationView,
    ActiveHour => ActiveHourView,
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
    /// A record that names one project was to be made in another project's graph, or was given that name
    /// after it was made, taken in or changed in a transaction there. Nothing of the transaction is written.
    #[error("a record of project {named} was to be written in the graph of project {bound}")]
    OtherProject { named: EntityId, bound: EntityId },
    /// A record was to be written in a project's graph, or taken into the project from another, that would not
    /// belong to whom its project belongs to, or would belong to someone where the project belongs to no one,
    /// or whose owner was changed there.
    /// Nothing of the transaction is written.
    #[error("{} would be written with another owner than its project gives it", .record.to_base64())]
    NotItsProjectsOwner { record: EntityId },
    /// The `Ownership` of a record was to be changed, which no write of a project's graph does: a record
    /// belongs to whom its project belongs to, from its first event ([`ProjectTransaction::edit_part`]).
    #[error("{} belongs to whom its project belongs to, which no command changes", .record.to_base64())]
    OwnershipIsTheProjects { record: EntityId },
    /// This build has no id of its own for the Commons' `Ownership`, so whether a project carries it
    /// cannot be told: a fault of the build, never taken for a project without an owner.
    #[error("this build of fwd has no id for the component Ownership, by which a project names its owner")]
    OwnershipWithoutId,
    /// A transaction was to be committed in which creations of records in an owned project were begun
    /// and not finished ([`ProjectTransaction::create`]), as many as it names. Each may have left its
    /// record half made, and one refused at its first step, which left nothing, counts as well.
    /// Nothing of the transaction is written.
    #[error("{0} of the creations in the transaction did not finish, so none of it was written")]
    HalfMade(usize),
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
    /// A write through a graph held to a connection ([`ProjectGraph::with_write_gate`]) began while no
    /// connection was up. Nothing of it was sent.
    #[error("not connected to the node that keeps the records, so nothing was sent")]
    NotConnected,
    /// The connection that a graph's writes are held to ([`ProjectGraph::with_write_gate`]) was lost
    /// while a write was committed, whose own error this holds where it ended with one. The node that
    /// keeps the records may have the write or not, so that sending it again may make a record twice.
    /// Only a page loaded again shows which: where the commit ended without an error, this node holds
    /// the change either way, and nothing more is written through it ([`ProjectGraphError::WritesStopped`]).
    #[error("the connection was lost while this was being saved, so it may or may not have been saved: reload the page, then look before sending it again")]
    MayNotHaveReached(#[source] Option<Box<MutationError>>),
    /// A write through a graph held to a connection ([`ProjectGraph::with_write_gate`]) was to begin,
    /// or to be committed, after an earlier one left this node with a change that the node that keeps
    /// the records may not have. Nothing of it was sent.
    #[error("an earlier change may not have been saved, so this page saves nothing more until it is reloaded, and nothing of this was sent")]
    WritesStopped,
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
    /// Whether it is known that the node holds a record of a conversation
    /// ([`ProjectGraph::holds_session_conversations`]).
    conversations_held: held::KnownHeld,
    /// Whether it is known that the node keeps a former id ([`ProjectGraph::holds_former_ids`]).
    former_ids_held: held::KnownHeld,
    /// Whether it is known that the node holds an active hour of a session (`active_hours`).
    active_hours_held: held::KnownHeld,
    /// Whom the project belongs to, once it is known.
    owner: Owner,
    /// The connection the graph's writes are held to, where they are held to one.
    gate: Option<WriteGate>,
}

impl ProjectGraph {
    fn bound(ctx: Context, project: EntityId, owner: Owner) -> ProjectGraph {
        ProjectGraph {
            ctx,
            project,
            conversations_held: Default::default(),
            former_ids_held: Default::default(),
            active_hours_held: Default::default(),
            owner,
            gate: None,
        }
    }

    /// The graph of the project `project` is the record of, made from this one: it shares what
    /// this one knows of the node ([`held::KnownHeld`]) and the connection its writes are held to
    /// (`write_gate`), and nothing of whom this one's project belongs to.
    fn sibling(&self, project: EntityId) -> ProjectGraph {
        ProjectGraph { project, owner: Owner::not_known(), ..self.clone() }
    }

    /// The records of the project `uuid` names, of which there is one once the daemon hosts it.
    async fn records_of(ctx: &Context, uuid: Uuid) -> Result<Vec<ProjectView>, RetrievalError> {
        ctx.fetch::<Project>(equals("uuid", Value::String(uuid.to_string()))).await
    }

    /// The graph of the project `uuid` names, for a client of the daemon that hosts it, and for a
    /// person signed in to a server that shares its node among people. It opens also where whom the
    /// project belongs to cannot be read: the first creation in it then asks again and gives the
    /// error ([`ProjectTransaction::create`]).
    pub async fn open(ctx: Context, uuid: Uuid) -> Result<ProjectGraph, ProjectGraphError> {
        let found = Self::records_of(&ctx, uuid).await?;
        match found.as_slice() {
            [one] => {
                let owner = Owner::of_record(&ctx, one).await;
                Ok(Self::bound(ctx, one.id(), owner))
            }
            [] => Err(ProjectGraphError::NotHosted(uuid)),
            several => Err(ProjectGraphError::Duplicated { uuid, records: several.iter().map(View::id).collect() }),
        }
    }

    /// The graph of the project `uuid` names, for the daemon as it hosts the project: its record
    /// made when the store has none, and given `name`, the name the index has for it now. A project
    /// that it makes belongs to no one, so on a node shared among people a person's project is made
    /// by [`ProjectGraph::create_owned`]. Where whom a project found belongs to cannot be read, it
    /// gives the graph as [`ProjectGraph::open`] does, and the first creation gives the error.
    pub async fn ensure(ctx: Context, uuid: Uuid, name: &str) -> Result<ProjectGraph, ProjectGraphError> {
        let found = Self::records_of(&ctx, uuid).await?;
        let (project, owner) = match found.as_slice() {
            [] => {
                let trx = ctx.begin();
                let made = trx.create(&Project { uuid: uuid.to_string(), name: name.to_string() }).await?.id();
                trx.commit().await?;
                (made, Owner::no_one())
            }
            [one] => {
                let owner = Owner::of_record(&ctx, one).await;
                if one.name()? != name {
                    let trx = ctx.begin();
                    one.edit(&trx)?.name()?.set(&name.to_string())?;
                    trx.commit().await?;
                }
                (one.id(), owner)
            }
            several => {
                return Err(ProjectGraphError::Duplicated { uuid, records: several.iter().map(View::id).collect() })
            }
        };
        Ok(Self::bound(ctx, project, owner))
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
        write_gate::commit(self.gate.as_ref(), trx).await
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

    /// The relations of any of `kinds` from any of `records`, whichever project made them, read at once
    /// however many the records and the kinds are; none for no record.
    pub async fn relations_of_kinds_from_any(
        &self,
        records: &BTreeSet<EntityId>,
        kinds: &[RelationKind],
    ) -> Result<Vec<RelationView>, RetrievalError> {
        if records.is_empty() {
            return Ok(Vec::new());
        }
        self.ctx.fetch::<Relation>(relations_of_kinds_from_any(records, kinds)).await
    }

    /// The messages whose `field`, one of the fields that say what a message is about (`task`,
    /// `anchor`, `scope`, `decision`) or which thread it is in (`thread`, `reply_to`), holds the
    /// record `about`, whichever project wrote them: a message about a record is a connection to it,
    /// as a relation is, so it shows on the record wherever it was written (D176). Each is read as
    /// `R`, whole or as the parts a reader needs, the one that holds `field` among them.
    pub async fn messages_about<R: RecordViews<Own = PlacementView>>(
        &self,
        field: &str,
        about: EntityId,
    ) -> Result<Vec<R>, RetrievalError> {
        self.ctx.fetch::<R::Select>(selecting(equals(field, Value::Ref(about)))).await
    }

    /// The messages whose `field` holds any of the records `ids`, each read as `R`, as
    /// [`ProjectGraph::messages_about`] reads those of one: in one read for each [`IDS_PER_READ`] of the
    /// ids, since each read walks every message the store holds, whatever it finds. For no ids nothing is
    /// read. The messages come in no order, and a caller tells whose each is by its `field`.
    pub async fn messages_about_any<R: RecordViews<Own = PlacementView>>(
        &self,
        field: &str,
        ids: &BTreeSet<EntityId>,
    ) -> Result<Vec<R>, RetrievalError> {
        let mut messages = Vec::new();
        for part in by_ids::parts(ids) {
            messages.extend(self.ctx.fetch::<R::Select>(selecting(among(field, &part))).await?);
        }
        Ok(messages)
    }

    /// The notifications that told someone of the question `message`, whatever their status, each in
    /// its recipient's project, whose inbox lists it: that of whoever it asks now, that of each who
    /// answered first for it before (`routing::plan_for_waiting_questions`), and that of each it
    /// mentions.
    pub async fn notifications_of_question(&self, message: EntityId) -> anyhow::Result<Vec<NotificationView>> {
        let telling: Vec<_> = ADDRESSED_GIVES.iter().map(|t| format!("notification_type = '{t}'")).collect();
        // Guarded by IS NOT NULL for Ankurah task g5M3ZVqe, as `selections::open_questions_by` is.
        let naming =
            format!("({}) AND originator.message_id IS NOT NULL AND originator.message_id = ?", telling.join(" OR "));
        Ok(self.ctx.fetch::<Notification>(with_string(&naming, &message.to_base64())?).await?)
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

    /// Whether the node keeps a former id, in any project: asked of the store until it has said yes
    /// (`held`), so that where former ids are kept a command and a page each ask this small question
    /// once. A node whose records were never renumbered, as none of a new store's were, keeps none.
    async fn holds_former_ids(&self) -> Result<bool, RetrievalError> {
        self.former_ids_held.ask::<FormerId>(&self.ctx).await
    }

    /// The former ids `args` selects: none, unread, while the node keeps none
    /// ([`ProjectGraph::holds_former_ids`]), where the read would load the whole store. Each read of
    /// former ids here goes through this one, so that none of its callers has to ask first.
    async fn former_ids_where(&self, args: impl Into<MatchArgs<Parsed>>) -> Result<Vec<FormerIdView>, RetrievalError> {
        if !self.holds_former_ids().await? {
            return Ok(Vec::new());
        }
        self.ctx.fetch::<FormerId>(args.into()).await
    }

    /// What every project keeps of the former id `id` (`former_ids`), of which whoever asks says whose
    /// decides ([`ProjectGraph::renumbered_in_any_project`], [`ProjectGraph::renumbered_own_first`]).
    async fn kept_of(&self, id: EntityId) -> Result<Vec<FormerIdView>, RetrievalError> {
        self.former_ids_where(selecting(equals("former", Value::String(id.to_base64())))).await
    }

    /// The record that `id`, an id a record had before it was renumbered, names now, in whichever
    /// project keeps that former id: every project's weigh alike. None when no project keeps it, or
    /// when the projects that keep it name different records, which would be a guess.
    async fn renumbered_in_any_project(&self, id: EntityId) -> Result<Option<EntityId>, ProjectGraphError> {
        Ok(one_record(&self.kept_of(id).await?)?)
    }

    /// The record that `id`, which may be an id a record had before it was renumbered, names now, for
    /// a page that shows this project and meets the id in its address or in a text: the one the
    /// project's own former ids name, and, where the project keeps no such former id, the one those
    /// of the other projects do, since an id names a record of any project (D181). None when no
    /// project keeps it, or when those that decide name different records, which would be a guess.
    /// One read answers for every project, so that an id the project keeps no former id for, as the
    /// present id of another project's record is, costs no second one.
    pub async fn renumbered_own_first(&self, id: EntityId) -> Result<Option<EntityId>, ProjectGraphError> {
        let (mut own, mut others) = (Vec::new(), Vec::new());
        for kept in self.kept_of(id).await? {
            // One whose project cannot be read may be the project's own, so it fails the lookup
            // rather than leave the answer to the others.
            if kept.project_id()? == self.project {
                own.push(kept);
            } else {
                others.push(kept);
            }
        }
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
            None => match self.renumbered_in_any_project(id).await? {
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
            None => match self.renumbered_in_any_project(id).await? {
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
    /// none when the node holds no record of a kind a reference names. The record is read once and
    /// asked for the components of each kind in turn, since what cites it does not say its kind: a
    /// read for each kind would ask the daemon again each time, and the session view names every
    /// cited record at each of its reads.
    async fn referent(&self, id: EntityId) -> Result<Option<(EntityId, EntityId, Referent)>, ProjectGraphError> {
        let at = |project: Result<EntityId, PropertyAccessError>, referent| Ok(Some((id, project?, referent)));
        let Some(record) = absent(self.ctx.get::<Entity>(id).await)? else { return Ok(None) };
        if let Some(title) = self.component_of::<TitleView>(&record).await? {
            if let Some(t) = self.component_of::<TaskView>(&record).await? {
                return at(t.project_id(), Referent::Task { title: title.title()?, status: t.status()? });
            }
            if let Some(d) = self.component_of::<DecisionView>(&record).await? {
                let referent = Referent::Decision { number: d.number()?, title: title.title()?, status: d.status()? };
                return at(d.project_id(), referent);
            }
            if let Some(s) = self.component_of::<ScopeView>(&record).await? {
                return at(s.project_id(), Referent::Scope { title: title.title()?, status: s.status()? });
            }
            // One no project placed is no record of fwd's.
            if let Some(placement) = self.component_of::<PlacementView>(&record).await? {
                if self.component_of::<IntentionView>(&record).await?.is_some() {
                    return at(placement.project_id(), Referent::Intention(title));
                }
                if self.component_of::<MemoryView>(&record).await?.is_some() {
                    return at(placement.project_id(), Referent::Memory(title));
                }
            }
        }
        if let Some(m) = self.component_of::<MessageView>(&record).await? {
            let routing = self.component_of::<MessageRoutingView>(&record).await?;
            if let (Some(routing), Some(placement)) = (routing, self.component_of::<PlacementView>(&record).await?) {
                let words = crate::reason::first_words(&text(m.content())?, crate::reason::NAME_WORDS);
                return at(placement.project_id(), Referent::Message { words, status: routing.status()? });
            }
        }
        if let Some(a) = self.component_of::<CodeAnchorView>(&record).await? {
            let lines = if a.whole_file()?.unwrap_or(false) { None } else { Some((a.start_line()?, a.end_line()?)) };
            return at(a.project_id(), Referent::Anchor { path: a.path()?, lines });
        }
        if let Some(p) = self.component_of::<PrincipalView>(&record).await? {
            return at(p.project_id(), Referent::Principal { handle: p.handle()? });
        }
        if let Some(r) = self.component_of::<RelationView>(&record).await? {
            let referent = match r.stored_kind()? {
                StoredRelationKind::Known(RelationKind::TouchedBy) => Referent::Touch { memory: r.from_id()? },
                kind => Referent::Relation { kind },
            };
            return at(r.project_id(), referent);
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
        self.former_ids_where(selecting(any)).await
    }

    /// The former ids, of every project, that start with `prefix`, the start of an id someone
    /// typed: the former ids it may name, read as one range of their text ([`starting`]) rather
    /// than every former id the node keeps, which are tens of thousands.
    pub async fn former_ids_starting(&self, prefix: &str) -> Result<Vec<FormerIdView>, RetrievalError> {
        // An id's text is ASCII, so no former id starts with any other character.
        if !prefix.is_ascii() {
            return Ok(Vec::new());
        }
        self.former_ids_where(selecting(starting("former", prefix))).await
    }

    /// The project's own former ids that start with `prefix`, read as
    /// [`ProjectGraph::former_ids_starting`] reads every project's: what a name that is its
    /// project's own, a principal's, may name by a former id.
    pub async fn own_former_ids_starting(&self, prefix: &str) -> Result<Vec<FormerIdView>, RetrievalError> {
        if !prefix.is_ascii() {
            return Ok(Vec::new());
        }
        self.former_ids_where(self.scoped(selecting(starting("former", prefix)).into())).await
    }

    /// The tasks assigned to `principal` that are not done, cancelled or rejected, of every
    /// project: a task moved to another project keeps its assignee.
    pub async fn unfinished_tasks_assigned_to(
        &self,
        principal: EntityId,
    ) -> anyhow::Result<Vec<(TaskView, TaskParts)>> {
        let unfinished = unfinished_tasks_assigned_to(principal)?;
        Ok(self.ctx.fetch::<<(TaskView, TaskParts) as RecordViews>::Select>(unfinished).await?)
    }

    /// The tasks assigned to any of `principals` that are not done, cancelled or rejected, of every
    /// project, read at once however many the principals are; none for no principal.
    pub async fn unfinished_tasks_assigned_to_any(
        &self,
        principals: &BTreeSet<EntityId>,
    ) -> anyhow::Result<Vec<(TaskView, TaskParts)>> {
        if principals.is_empty() {
            return Ok(Vec::new());
        }
        let unfinished = unfinished_tasks_assigned_to_any(principals)?;
        Ok(self.ctx.fetch::<<(TaskView, TaskParts) as RecordViews>::Select>(unfinished).await?)
    }

    /// The open messages `principal` wrote that ask someone, or no one in particular, of every
    /// project: a message moved with its task keeps its author.
    pub async fn open_questions_by(&self, principal: EntityId) -> anyhow::Result<Vec<(PlacementView, MessageParts)>> {
        self.messages(open_questions_by(principal)?).await
    }

    /// The open messages that ask `principal` by its id, of every project: a message moved with its
    /// task keeps its addressee.
    pub async fn open_questions_to(&self, principal: EntityId) -> anyhow::Result<Vec<(PlacementView, MessageParts)>> {
        self.messages(open_questions_to(principal)?).await
    }

    /// The messages that answer any of `messages` in its thread, whichever project wrote them: those
    /// that reply to it, and those of the thread it opens, in one read for each [`IDS_PER_READ`] of
    /// them; none for no message. They come in no order, each once, and a caller tells which it
    /// answers by its `reply_to` and its `thread`. A question asked of the person has been answered
    /// once one of its answers is theirs (`session_view`), as the page's Waiting on you counts it.
    pub async fn answers_to_any(
        &self,
        messages: &BTreeSet<EntityId>,
    ) -> anyhow::Result<Vec<(PlacementView, MessageParts)>> {
        // By its id, since one that replies to a message of one part may be of the thread that a
        // message of another opens.
        let mut answers = BTreeMap::new();
        for part in by_ids::parts(messages) {
            answers.extend(self.messages(answers_to_any(&part)?).await?.into_iter().map(|a| (a.0.id(), a)));
        }
        Ok(answers.into_values().collect())
    }

    /// The messages `selection` names, whole, whichever project wrote them.
    async fn messages(&self, selection: Selection<Parsed>) -> anyhow::Result<Vec<(PlacementView, MessageParts)>> {
        Ok(self.ctx.fetch::<(Placement, (Message, Created, MessageRouting))>(selection).await?)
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
    /// A relation that is no touch of a memory, by its kind, which this build may not know.
    Relation {
        kind: StoredRelationKind,
    },
    /// A touch of a memory, a `touched_by` relation, by the memory's id, which the relation holds: from
    /// the work a touch names, it is the way to the memory.
    Touch {
        memory: EntityId,
    },
    /// An intention, by the view of its title, which a reader reads where it names it.
    Intention(TitleView),
    /// A memory, by the view of its title, as an intention.
    Memory(TitleView),
}
