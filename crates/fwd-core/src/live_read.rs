//! The live queries that tell a reader that what it read may have changed, so that a view that
//! follows what a session holds (`fwd session view --follow`) reads it again when one of them
//! changes, and never on a timer. Each [`LiveRead`] is the live form of one read the view is made
//! from, keyed by what it selects by, so that the set the last read needs is compared with the set
//! open and only the difference is opened or dropped. A change is only the signal to read again:
//! the read says what changed.

use crate::model::*;
use crate::project_graph::{ProjectGraph, ProjectRecord};
use crate::subject::{Session, SessionSubjects};
use crate::working_set::questions_by_name;
use ankurah::component::Views;
use ankurah::core::livequery::EntityLiveQuery;
use ankurah::error::RetrievalError;
use ankurah::signals::{Listener, ListenerGuard, Signal};
use ankurah::{EntityId, LiveQuery};
use ankurah_commons::cognition::IntentionView;
use ankurah_commons::text::QuotationView;
use anyhow::Result;
use std::collections::BTreeSet;

/// The live form of one read of what a session holds.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LiveRead {
    /// Every project of the node, which a project made joins.
    Projects,
    /// The records of a Claude Code conversation, of every project: the one the first command that
    /// carries the conversation with its session's key makes, and a later one that gives the
    /// conversation to another session (`session_key`). Only
    /// [`LiveRead::session_of_conversation`] gives it, where the node holds a record of a
    /// conversation.
    SessionOfConversation(FollowedConversation),
    /// Every record of a conversation of a Claude Code session, of every project, while the node
    /// holds none: any one made, by whichever command, says that the conversation a reader waits
    /// for may be recorded, and that [`LiveRead::SessionOfConversation`] can be listened to.
    AnySessionConversation,
    /// The active hours of a session from an hour on, in every project: each that its agents open, and each
    /// of the past that is recorded later. Only [`LiveRead::active_hours_of`] gives it, where the node holds
    /// an active hour.
    ActiveHours(FollowedHours),
    /// Every active hour, of every session and project, while the node holds none: the first recorded, of
    /// whichever session, says that [`LiveRead::ActiveHours`] can be listened to.
    AnyActiveHour,
    /// The principals of a project bound to an agent of a session, by the subjects a reader of the
    /// session listens to: one that names itself or is bound, retires, is renamed or selects another
    /// role.
    SessionPrincipals { project: ProjectRecord, subjects: SessionSubjects },
    /// The tasks assigned to a principal that are not finished, wherever they are.
    TasksAssignedTo(EntityId),
    /// The tasks assigned to any of several principals that are not finished, wherever they are:
    /// those of a session's retired principals, of which its view keeps the ones on hold.
    TasksAssignedToAny(BTreeSet<EntityId>),
    /// The attachments of memories to any of several principals, whichever project made them: those
    /// of a session, whose view hears by this one read of a memory attached to it, let go or
    /// touched, since a touch dates the attachment.
    MemoriesAttachedToAny(BTreeSet<EntityId>),
    /// The comments on a task, wherever they were written: of a task on hold, the one that gives the
    /// reason of its hold (`hold::reason`), which arrives and is edited with no change to the task.
    CommentsOnTask(EntityId),
    /// The open questions a principal asked, wherever they are.
    QuestionsBy(EntityId),
    /// The open questions asked of a principal by its id, wherever they are.
    QuestionsTo(EntityId),
    /// The open questions of a project that ask a principal by its name, and, for a triage agent
    /// (`of_no_one`), those asked of no one in particular ([`questions_by_name`]).
    QuestionsByName { project: ProjectRecord, handle: String, of_no_one: bool },
    /// The answers in the threads of any of several questions, wherever they were written: of those that
    /// the agents of a session asked or are asked, whose view hears of an answer to any by this one read.
    AnswersToAny(BTreeSet<EntityId>),
    /// The task a row is about, a question's where it was asked about one, wherever the task is:
    /// its title, its finishing, or its move to another project, each of which the row shows.
    AboutTask(EntityId),
    /// The intentions assigned to a principal, of any project: an assignment made or taken off.
    IntentionsAssignedTo(EntityId),
    /// An intention assigned to a principal, wherever it is: its title, its description, or its
    /// ending, each of which a component of its own records, since a change to any component of the
    /// entity changes the query's result.
    AssignedIntention(EntityId),
    /// The `relates_to` relations to an assigned intention, which join its quotations to it: one
    /// made or retracted.
    QuotationsOf(EntityId),
    /// A record joined to an assigned intention, a quotation of its words, wherever it is: the
    /// words, who wrote them down and when, or whose they are, which components of its own record,
    /// since a change to any component of the entity changes the query's result.
    Quotation(EntityId),
}

/// The conversation whose records [`LiveRead::SessionOfConversation`] listens to, which only
/// [`LiveRead::session_of_conversation`] gives, where the node holds a record of a conversation:
/// where it holds none, the store would answer a read by conversation by loading every record it
/// holds (`ProjectGraph::holds_session_conversations`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FollowedConversation(String);

/// The hours that [`LiveRead::ActiveHours`] listens to, which only [`LiveRead::active_hours_of`] gives, where
/// the node holds an active hour: where it holds none, the store would answer a read by session or by hour by
/// loading every record it holds (`ProjectGraph::holds_active_hours`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FollowedHours {
    /// The session, by each name an hour of its own may be recorded under.
    names: BTreeSet<Session>,
    /// The hour from which on they are, by its first millisecond, whether or not it is one of them.
    from: i64,
}

/// A live read open on the daemon, which calls the listener it was opened with at each change of
/// its results, its first results included, until it is dropped.
pub struct Listening {
    // Declared first, so dropped first: the guard holds the query's broadcast.
    _listener: ListenerGuard,
    query: EntityLiveQuery,
}

impl Listening {
    /// Why the query can no longer be relied on to tell of a change, when it cannot: Ankurah gave up
    /// on it, as it does on a daemon that came back without it.
    pub fn failure(&self) -> Option<String> {
        self.query.error().value().map(|error| error.to_string())
    }
}

impl LiveRead {
    /// What a reader named by the conversation `conversation` listens to for the session it belongs
    /// to, through `graph`, any project's graph of the node: the conversation's records where the
    /// node holds a record of a conversation, which tell of the one that names its session and of
    /// a later one that gives it to another session, and any record of a conversation where it
    /// holds none, whose first one wakes the reader to read again and listen to the conversation's
    /// own.
    pub async fn session_of_conversation(graph: &ProjectGraph, conversation: &str) -> Result<LiveRead> {
        Ok(match graph.holds_session_conversations().await? {
            true => LiveRead::SessionOfConversation(FollowedConversation(conversation.to_string())),
            false => LiveRead::AnySessionConversation,
        })
    }

    /// What a reader of the active hours recorded under any of `names`, a session's, from `from` on, the first
    /// millisecond of an hour, listens to through `graph`, any project's graph of the node: those hours where
    /// the node holds an hour, and any hour where it holds none, whose first one wakes the reader to read
    /// again and listen to the session's own.
    pub(crate) async fn active_hours_of(
        graph: &ProjectGraph,
        names: BTreeSet<Session>,
        from: i64,
    ) -> Result<LiveRead, RetrievalError> {
        Ok(match graph.holds_active_hours().await? {
            true => LiveRead::ActiveHours(FollowedHours { names, from }),
            false => LiveRead::AnyActiveHour,
        })
    }

    /// Opens the live query through `graph`, any project's graph of the node, calling `listener`
    /// at each change.
    pub fn listen(&self, graph: &ProjectGraph, listener: Listener) -> Result<Listening> {
        Ok(match self {
            LiveRead::Projects => listening(graph.query_projects()?.into(), listener),
            LiveRead::SessionOfConversation(FollowedConversation(conversation)) => {
                listening(graph.query_sessions_of_conversation(conversation)?, listener)
            }
            LiveRead::AnySessionConversation => listening(graph.query_every_session_conversation()?, listener),
            LiveRead::ActiveHours(FollowedHours { names, from }) => {
                listening(graph.query_active_hours_of_any(names, *from)?.into(), listener)
            }
            LiveRead::AnyActiveHour => listening(graph.query_every_active_hour()?.into(), listener),
            LiveRead::SessionPrincipals { project, subjects } => {
                let bound = graph.graph_of_project(project).query::<PrincipalView>(subjects.selection()?)?;
                listening(bound.into(), listener)
            }
            LiveRead::TasksAssignedTo(principal) => {
                listening(graph.query_unfinished_tasks_assigned_to(*principal)?, listener)
            }
            LiveRead::TasksAssignedToAny(principals) => {
                listening(graph.query_unfinished_tasks_assigned_to_any(principals)?, listener)
            }
            LiveRead::MemoriesAttachedToAny(principals) => {
                listening(graph.query_relations_to_any(principals, RelationKind::AttachedTo)?, listener)
            }
            LiveRead::CommentsOnTask(task) => listening(graph.query_messages_about("task", *task)?.into(), listener),
            LiveRead::QuestionsBy(principal) => listening(graph.query_open_questions_by(*principal)?, listener),
            LiveRead::QuestionsTo(principal) => listening(graph.query_open_questions_to(*principal)?, listener),
            LiveRead::QuestionsByName { project, handle, of_no_one } => {
                let there = graph.graph_of_project(project);
                listening(
                    there.query::<(PlacementView, MessageRoutingView)>(questions_by_name(handle, *of_no_one)?)?.into(),
                    listener,
                )
            }
            LiveRead::AnswersToAny(questions) => listening(graph.query_answers_to_any(questions)?.into(), listener),
            LiveRead::AboutTask(task) => listening(graph.query_followed::<TaskView>(*task)?, listener),
            LiveRead::IntentionsAssignedTo(principal) => {
                listening(graph.query_relations_to(*principal, Some(RelationKind::AssignedTo))?, listener)
            }
            LiveRead::AssignedIntention(intention) => {
                listening(graph.query_followed::<(PlacementView, IntentionView)>(*intention)?, listener)
            }
            LiveRead::QuotationsOf(intention) => {
                listening(graph.query_relations_to(*intention, Some(RelationKind::RelatesTo))?, listener)
            }
            LiveRead::Quotation(quotation) => {
                listening(graph.query_followed::<(PlacementView, QuotationView)>(*quotation)?, listener)
            }
        })
    }
}

fn listening<R: Views>(query: LiveQuery<R>, listener: Listener) -> Listening {
    Listening { _listener: query.listen(listener), query: query.into() }
}
