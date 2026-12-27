//! The sections of the view: what each is and how it stands beside the others. What a row of one
//! says is in `rows`.

mod rows;

pub(super) use rows::Asked;
pub use rows::{status_words, About, Byline, Row, RowKind, Tag, Tone, TOUCHED};

use crate::model::MessagePriority;
use serde::Serialize;

/// One section of the view, of the session's own or of a principal's group: a headed list of rows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct List {
    pub section: ListKind,
    pub prominence: Prominence,
    pub title: String,
    /// What is said of the list: records left out, and records that could not be read.
    pub lines: Vec<String>,
    /// How many rows it shows, of how many it holds.
    pub shown: usize,
    pub of: usize,
    /// How many of the questions it holds, shown or not, are blockers ([`Row::priority`]), for
    /// Waiting On You; absent from any other list.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blockers: Option<usize>,
    /// The page's own list of what it holds, after the page's address, where there is one and
    /// rows were left out.
    pub more: Option<String>,
    pub records: Vec<Row>,
}

/// The sections of the view, in the order they stand: the session's own, then a principal's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ListKind {
    /// The intentions assigned to the principals of the session's own thread that it holds.
    ActiveIntentions,
    /// The open questions the principal asked the person that the person has not answered.
    WaitsOnYou,
    /// The questions asked of the principal, then the tasks assigned to it that it works on now: in
    /// progress, or in review.
    ActiveTasks,
    /// The tasks assigned to it that are next up: open, or proposed.
    Backlog,
    /// The tasks assigned to it that are on hold, each with the reason of its hold.
    OnHold,
    /// The open questions it asked of anyone else, or of no one in particular.
    WaitsOnOthers,
}

/// How a section is drawn beside the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Prominence {
    /// Above everything else: the session's active intentions.
    Primary,
    Secondary,
    /// A heading with the count of what the section holds, collapsed until the person expands it:
    /// the backlog and the tasks on hold, which are not what the agent works on now.
    Collapsed,
}

impl ListKind {
    fn title(self) -> &'static str {
        match self {
            ListKind::ActiveIntentions => "Active Intentions",
            ListKind::WaitsOnYou => "Waiting On You",
            ListKind::ActiveTasks => "Active Tasks",
            ListKind::Backlog => "Backlog",
            ListKind::OnHold => "On Hold",
            ListKind::WaitsOnOthers => "Waiting On Others",
        }
    }

    fn prominence(self) -> Prominence {
        match self {
            ListKind::ActiveIntentions => Prominence::Primary,
            ListKind::WaitsOnYou | ListKind::ActiveTasks | ListKind::WaitsOnOthers => Prominence::Secondary,
            ListKind::Backlog | ListKind::OnHold => Prominence::Collapsed,
        }
    }

    /// The list of this kind that shows every one of `records`, with `lines` said of it.
    pub(super) fn list(self, lines: Vec<String>, records: Vec<Row>) -> List {
        let blockers = || records.iter().filter(|row| row.priority == Some(MessagePriority::Now)).count();
        List {
            section: self,
            prominence: self.prominence(),
            title: self.title().into(),
            lines,
            shown: records.len(),
            of: records.len(),
            blockers: (self == ListKind::WaitsOnYou).then(blockers),
            more: None,
            records,
        }
    }
}
