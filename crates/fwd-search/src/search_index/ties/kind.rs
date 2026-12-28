//! The kinds of tie, by the words fwd has for them.

use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ValueRef};

/// How a record is attached to a thing: the field or the relation that says so, by fwd's word
/// for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TieKind {
    /// The project a record belongs to.
    Project,
    /// The task a message is about.
    Task,
    /// The decision a message is about.
    Decision,
    /// The scope a message is about, or the scope a decision governs.
    Scope,
    /// The message that opens the thread a reply is in.
    Thread,
    WorkedIn,
    /// A `cites` relation, or a decision that the record's text names by its number.
    Cites,
    SubtaskOf,
    DependsOn,
    RelatesTo,
    /// The task or the message whose work surfaced a task.
    DiscoveredFrom,
    /// The task or the message a task exists because of.
    MotivatedBy,
    Concerns,
    StepOf,
    Mention,
}

impl TieKind {
    /// The kinds of tie a field of a record gives.
    const OF_FIELDS: [TieKind; 5] =
        [TieKind::Project, TieKind::Task, TieKind::Decision, TieKind::Scope, TieKind::Thread];

    /// The kinds of tie a relation gives, each by the word fwd has for that kind of relation.
    const OF_RELATIONS: [TieKind; 10] = [
        TieKind::WorkedIn,
        TieKind::Cites,
        TieKind::SubtaskOf,
        TieKind::DependsOn,
        TieKind::RelatesTo,
        TieKind::DiscoveredFrom,
        TieKind::MotivatedBy,
        TieKind::Concerns,
        TieKind::StepOf,
        TieKind::Mention,
    ];

    /// The kinds of tie by which a message is on a thing: the task and the decision it is about, the message
    /// that opens its thread, and what a comment concerns, as one on an intention does. A message can be on
    /// several things so, and carries the ties of the first of them alone (`record.on_record`).
    pub(in crate::search_index) const OF_A_MESSAGE_ON_A_THING: [TieKind; 4] =
        [TieKind::Task, TieKind::Decision, TieKind::Thread, TieKind::Concerns];

    /// fwd's word for the field or the kind of relation.
    pub fn word(self) -> &'static str {
        match self {
            TieKind::Project => "project",
            TieKind::Task => "task",
            TieKind::Decision => "decision",
            TieKind::Scope => "scope",
            TieKind::Thread => "thread",
            TieKind::WorkedIn => "worked_in",
            TieKind::Cites => "cites",
            TieKind::SubtaskOf => "subtask_of",
            TieKind::DependsOn => "depends_on",
            TieKind::RelatesTo => "relates_to",
            TieKind::DiscoveredFrom => "discovered_from",
            TieKind::MotivatedBy => "motivated_by",
            TieKind::Concerns => "concerns",
            TieKind::StepOf => "step_of",
            TieKind::Mention => "mention",
        }
    }

    /// The tie a relation of the kind fwd calls `word` gives, and none for a kind that ties
    /// nothing.
    pub(in crate::search_index) fn of_relation(word: &str) -> Option<TieKind> {
        TieKind::OF_RELATIONS.into_iter().find(|kind| kind.word() == word)
    }
}

impl FromSql for TieKind {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        let word = value.as_str()?;
        let kind = TieKind::OF_FIELDS.into_iter().chain(TieKind::OF_RELATIONS).find(|kind| kind.word() == word);
        kind.ok_or_else(|| FromSqlError::Other(format!("`{word}` is no kind of tie this build holds").into()))
    }
}
