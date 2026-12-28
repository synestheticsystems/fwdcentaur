//! The sections of the view: what each is, how it stands beside the others, and what it holds, its
//! rows or, where it is divided by agent, each agent's. Which section a record of the session's
//! principals stands in is said in `lists`, what its row says in `rows`, and which rows the pane's
//! document leaves out to stay short in `fit`. The section of the memories attached to the
//! session is made in `super::memory`.

// The page shows all the session holds, so its build has no cut to ask for.
#[cfg(not(target_arch = "wasm32"))]
mod fit;
mod lists;
mod rows;

pub(super) use lists::one_project;
pub use rows::{status_words, About, Byline, Row, RowAgent, RowKind, Tag, Tone, TOUCHED};

use crate::model::MessagePriority;
use ankurah::EntityId;
use serde::Serialize;

/// One section of the view: a headed list of rows, or, where it is divided by agent, a headed list
/// of [`AgentWork`]. Each stands once, for the whole session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct List {
    pub section: ListKind,
    pub prominence: Prominence,
    pub title: String,
    /// What is said of the list: how its rows stand, where that is not plain from them, records left
    /// out, and records that could not be read.
    pub lines: Vec<String>,
    /// How many rows it shows, those under its agents among them, of how many it holds.
    pub shown: usize,
    pub of: usize,
    /// How many of the questions it holds, shown or not, are blockers ([`Row::priority`]), for
    /// Waiting On You; absent from any other list.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blockers: Option<usize>,
    /// The page's own list of what it holds, after the page's address, where there is one and
    /// rows were left out, as they are in the pane's document alone (`Held::document_for_pane`).
    pub more: Option<String>,
    /// Its rows; none where it is divided by agent.
    pub records: Vec<Row>,
    /// Its rows by the agent whose work they are, only in [`ListKind::ActiveTasks`], and there only
    /// where several agents of the session have work in it; none otherwise.
    pub agents: Vec<AgentWork>,
}

/// What one agent of the session works on, under the agent's name, in a section divided by agent.
/// An agent bound to principals in several projects is one agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AgentWork {
    /// The id of the first of the agent's principals that hold a row here, in the order of the
    /// session's principals, written as its base64: one that holds none changes neither it nor the
    /// agent's place.
    pub id: EntityId,
    /// The agent's name; the names of its principals that hold the rows, in the same order, where
    /// they have several.
    pub title: String,
    /// What the agent is, its role, and, unless the section's agents all work there in one and the
    /// same project, its project; each of them, where its principals that hold the rows have
    /// several.
    pub tags: Vec<Tag>,
    pub records: Vec<Row>,
}

/// The sections of the view, in the order they stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ListKind {
    /// The intentions assigned to the principals of the session's own thread that it holds.
    ActiveIntentions,
    /// The open questions the session's agents asked the person that the person has not answered,
    /// the most pressing first.
    WaitsOnYou,
    /// The questions the session's agents are asked, one asked of no one in particular among them
    /// where a triage agent of the session answers first for it, then the tasks assigned to them
    /// that they work on now: in progress, or in review.
    ActiveTasks,
    /// The tasks assigned to them that are next up: open, or proposed.
    Backlog,
    /// The tasks assigned to them that are on hold, each with the reason of its hold.
    OnHold,
    /// The open questions they asked of anyone else, or of no one in particular, but for those an
    /// agent of the session is asked, which stand among the active tasks.
    WaitsOnOthers,
    /// The open memories attached to any principal of the session, its own thread's or a
    /// subagent's, those of agents that have retired among them, the one that came to the session
    /// last first.
    Memories,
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
            ListKind::Memories => "Memories",
        }
    }

    fn prominence(self) -> Prominence {
        match self {
            ListKind::ActiveIntentions => Prominence::Primary,
            ListKind::WaitsOnYou | ListKind::ActiveTasks | ListKind::WaitsOnOthers | ListKind::Memories => {
                Prominence::Secondary
            }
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
            agents: Vec::new(),
        }
    }
}

impl List {
    /// Every row it shows, in order, those under its agents among them.
    pub fn rows(&self) -> impl Iterator<Item = &Row> {
        self.records.iter().chain(self.agents.iter().flat_map(|agent| &agent.records))
    }
}
