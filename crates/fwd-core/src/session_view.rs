//! The person's view of a Claude Code session: what the session holds in fwd, as one document that
//! the session's companion view draws in the page (crates/fwd-web/src/companion.rs), and a pane
//! beside the chat as its fallback (Daniel, 2026-11-13: it "must not be a wall of text, but a
//! really clean and readable list. I shouldn't even see any of the entity ids, but rather click
//! them to get more detail"). fwd owns what the view says, its order and what can be done from it,
//! so that whatever draws it knows no fwd verb and draws every section and every record the same
//! way: a principal is a [`Group`], a section a headed [`List`], a record a [`Row`], its title and
//! tags, that opens into its lines and its actions (docs/design/cli.md, "The person's view of a
//! session").
//!
//! First, at its root, the session's active intentions: those assigned to the principals bound to
//! its own thread, of any project, read as `fwd context` reads them (`intentions::assigned_to`),
//! each with what the person can do with it, so that they can answer an intention, correct it or
//! cross it out where they read it, and the agents that hold it hear at once. Then
//! the principals bound to the session's own thread, in every project, then those bound to its
//! subagents, each by project name, then by name, read by the one working-set read `fwd context`
//! makes (`working_set`), so that the two cannot disagree about what a session holds. The view is
//! the agent's status panel (D284, "The session view is the agent's status panel: Active Tasks, On
//! Hold, and under Waiting On You what its agents actually wait on the person for"), so for each
//! principal, in this order: what waits on the person, the open questions it asked them that they
//! have not answered in the question's thread, as the page's Waiting on you counts a question; its
//! active tasks, the questions asked of it and then the tasks assigned to it that it works on now;
//! its backlog, the tasks assigned to it that are next up; its tasks on hold; and what waits on
//! others, the open questions it asked of anyone else or of no one in particular. Which of the
//! three a task stands in is `fwd context`'s rule too (`TaskStatus::listed_as`). Its unread
//! notifications are counted on its group, and the ready tasks are not in the view. A retired
//! principal is left out, but for the tasks it left on hold, which stand in a group of its own
//! after the others, so that work an agent parked before its job ended stays in view until someone
//! finishes it. No string of the document holds an id: a text's references are named (`text`),
//! and a principal is named by its name.

mod action;
mod fit;
mod freshness;
mod intention;
mod person;
mod sections;
mod text;

pub use action::{Act, Action, Input};
pub use freshness::Freshness;
pub use person::{Person, Reader};
pub use sections::{status_words, About, Byline, List, ListKind, Prominence, Row, RowKind, Tag, Tone, TOUCHED};
pub use text::one_line;

use crate::live_read::LiveRead;
use crate::messages::MessageParts;
use crate::model::{PlacementView, TaskStatus};
use crate::project_graph::{ProjectGraph, ProjectGraphError, ProjectRecord};
use crate::route::{page_path, Route};
use crate::rules::ListedAs;
use crate::session_key;
use crate::working_set::{self, Extent, Holding, Known, SectionKind, SessionHoldings};
use ankurah::property::PropertyAccessError;
use ankurah::EntityId;
use anyhow::{anyhow, Result};
use sections::Asked;
use serde::Serialize;
use std::collections::{BTreeSet, HashMap};
use text::{plain, Cited, LINE_LIMIT, TITLE_LIMIT};

/// The document's title, the same in every state.
pub const TITLE: &str = "fwd Current Session";

/// What the section of the active intentions says when none is assigned to the session.
const NO_INTENTIONS: &str = "No active intentions recorded for this session yet.";

/// What the section of the active intentions says before fwd has read them.
const INTENTIONS_NOT_READ: &str = "fwd cannot read the intentions assigned to this session right now.";

/// What the view says while the daemon is out of reach, above what it last showed.
pub const OUT_OF_REACH: &str =
    "fwd's daemon is out of reach; this is what it last said, and it will show again when the daemon answers.";

/// How a principal the view cannot find is named, without its id.
const NOT_FOUND: &str = "someone fwd cannot find";

/// What the view says of a session no principal was ever bound to, with how its agent names itself.
const NEVER_BOUND: &str = "No fwd principal is bound to this session yet. Its agent names itself with `fwd principal add <name> --role <role>`.";

/// What the view says of a session whose principals have all retired. It has had agents, so
/// nothing tells it how one names itself.
const ALL_RETIRED: &str = "Every fwd principal bound to this session has retired.";

/// The view of one session at one moment. It holds no clock reading and no counter, so that two
/// documents are equal when nothing they show changed; an age is a tag's `at`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Document {
    pub title: String,
    /// The page's address, which each row's `path` follows; none while the daemon is out of reach.
    pub page: Option<String>,
    /// The address of this session's companion view, the page's route for it after `page`; none
    /// while the daemon is out of reach.
    pub companion: Option<String>,
    /// What is said of the whole view: that no principal is bound to the session yet, or that
    /// those bound to it have all retired, that the daemon is out of reach or a read failed, what
    /// keeps the reader from answering, and groups left out.
    pub lines: Vec<String>,
    /// The session's own sections, before its principals: its active intentions.
    pub sections: Vec<List>,
    pub principals: Vec<Group>,
}

/// A principal bound to the session, with the lists of what it holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Group {
    /// The principal's id, the same from one document to the next, written as its base64.
    pub id: EntityId,
    /// Its name.
    pub title: String,
    /// Whether the principal is bound to the session's own thread. A subagent's group, where it is
    /// not, stands under the session's own agent.
    pub own_thread: bool,
    /// Its role, its project, for a subagent the task it has in progress and how many active tasks
    /// it has, and how many unread notifications it has, when it has any.
    pub tags: Vec<Tag>,
    pub lines: Vec<String>,
    /// Those with records or lines, in [`ListKind`]'s order.
    pub sections: Vec<List>,
}

/// What the view is drawn from: the session's active intentions, the working set of every
/// principal bound to the session, the person it is for, and the names it shows in place of ids.
#[derive(Debug, Clone)]
pub struct Held {
    /// What the view listens to of the records of the conversation it was asked for by
    /// ([`LiveRead::session_of_conversation`]), whether or not one names its session yet: the
    /// first that does, and a later one that gives the conversation to another session, at which
    /// the view is refused when it is read again (`session_key::SessionsDisagree`). None where
    /// the view was asked for by the key of a session some conversation is recorded for: such a
    /// view shows the session of that key, and no conversation's records bear on it. A key that
    /// none is recorded for is taken for a conversation's id (`session_key::named`), and the view
    /// listens as it does for one.
    pub conversation_records: Option<LiveRead>,
    /// The Claude Code session's key.
    pub session: String,
    /// What each active principal of the session holds, those of its own thread first, then its
    /// subagents' ([`working_set::read_session`]).
    pub holdings: Vec<Holding>,
    /// What each retired principal of the session left on hold, in the same order
    /// ([`SessionHoldings::left_on_hold`]).
    left_on_hold: Vec<Holding>,
    /// Every retired principal of the session ([`SessionHoldings::retired`]): the view listens to
    /// their tasks, and a session that has one has had agents, whatever it has now.
    retired: BTreeSet<EntityId>,
    pub person: Person,
    /// Every project of the node.
    pub projects: Vec<ProjectRecord>,
    /// The name of every principal of every project, by id, which names the other party of a
    /// question.
    names: HashMap<EntityId, String>,
    cited: Cited,
    /// The session's active intentions as rows, made as they are read, since no address enters
    /// them; then how many assigned intentions could not be read.
    intentions: Vec<Row>,
    unreadable_intentions: usize,
    /// The ids `intentions::assigned_to` gives for the principals of the session's own thread,
    /// read or not, whose changes the view listens to.
    assigned: Vec<EntityId>,
    /// The records joined to those intentions, their quotations, which say whose words each holds,
    /// whose changes the view listens to (`intentions::joined_to`).
    quoted: Vec<EntityId>,
}

/// What a working set is read for the view: no ready tasks, the unread notifications counted rather
/// than listed, and the tasks on hold with their reasons.
fn extent() -> Extent {
    Extent {
        sections: vec![SectionKind::AskedOfYou, SectionKind::YouAsked, SectionKind::Assigned, SectionKind::Unread],
        ready_in: None,
        ready: 0,
        unread: 0,
        hold_reasons: true,
    }
}

/// Reads what the view of the Claude Code session `named` names is drawn from, for the person
/// `reader` names, through `graph`, any project's graph of the node: `named` is the session's key or
/// the id of any of its conversations (`session_key::named`), so that the view is the same whichever
/// it is given. The projects and their principals are read once.
pub async fn read(graph: &ProjectGraph, named: &str, reader: Reader<'_>) -> Result<Held> {
    let key = session_key::named(graph, named).await?;
    // Named by a conversation, the view listens to that conversation's records, whether or not one
    // names its session yet. They are what `session_key::named` reads to say which session the
    // view shows, and a second record that gives the conversation to another session, as two
    // first commands at once can leave one, turns a fresh read into a refusal
    // (`session_key::SessionsDisagree`). Such a record changes no principal and nothing else the
    // view listens to, so the conversation's records alone wake a followed view to the refusal.
    // Named by the key of a session some conversation is recorded for, the view shows the session
    // of that key, and listens to no conversation's records; a key that none is recorded for is
    // taken for a conversation's id (`session_key::named`).
    let named_by_key = key.origin == session_key::Origin::App && key.id == named;
    let conversation_records = match named_by_key {
        true => None,
        false => Some(LiveRead::session_of_conversation(graph, named).await?),
    };
    let session = key.id;
    let known = Known::read(graph).await?;
    let mut person = Person::resolve(&known, reader);
    let SessionHoldings { active: holdings, left_on_hold, retired } =
        working_set::read_session(graph, &known, &session, &extent()).await?;
    let waiting: Vec<EntityId> =
        holdings.iter().flat_map(Holding::asked_by).filter(|(r, to)| person.asked(r, to)).map(|(r, _)| r.id).collect();
    for question in waiting {
        let answers = graph.answers_to(question).await?;
        // An answer whose author cannot be read is not known to be the person's.
        let by_the_person = |(_, (_, written, _)): &(PlacementView, MessageParts)| {
            written.by().ok().and_then(|r| r.id().ok()).is_some_and(|author| person.is(author))
        };
        if answers.iter().any(by_the_person) {
            person.answered.insert(question);
        }
    }
    let here = known
        .projects
        .iter()
        .find(|(project, _)| project.record == graph.record())
        .map(|(project, _)| project.uuid)
        .ok_or_else(|| anyhow!("the node holds no record of the project the view joined through"))?;
    let records = || holdings.iter().chain(&left_on_hold).flat_map(|h| h.sections.iter().flat_map(|s| &s.records));
    let texts = records().flat_map(|r| [Some(r.title.as_str()), r.text.as_deref(), r.hold_reason()]).flatten();
    let cited = Cited::read(graph, here, texts, records().filter_map(|r| r.about)).await?;
    let names =
        known.projects.iter().flat_map(|(_, all)| all).filter_map(|p| Some((p.id(), p.handle().ok()?))).collect();
    let projects = known.projects.into_iter().map(|(project, _)| project).collect();
    let (mut intentions, mut unreadable_intentions) = (Vec::new(), 0);
    let (mut assigned, mut quoted) = (Vec::new(), Vec::new());
    for held in intention::held_by_own_thread(graph, &holdings).await? {
        assigned.push(held.id);
        match held.row(&person, &names, &mut quoted).await {
            Some(row) => intentions.push(row),
            // Said by count in the section, as a list says what of it could not be read.
            None => unreadable_intentions += 1,
        }
    }
    Ok(Held {
        conversation_records,
        session,
        holdings,
        left_on_hold,
        retired,
        person,
        projects,
        names,
        cited,
        intentions,
        unreadable_intentions,
        assigned,
        quoted,
    })
}

impl Held {
    /// The live queries whose changes can change the view: the projects, the records of the
    /// conversation the view was asked for by, where it was asked for by one, which say the
    /// session it belongs to ([`Held::conversation_records`]), each project's principals bound to the
    /// session, each principal's working set, with the comments on its tasks on hold, the tasks of the
    /// session's retired principals, read at once, with the comments on those they left on hold, the
    /// threads of the questions asked of the person, the task each question is about, the intentions
    /// assigned to the principals of the session's own thread, each of those intentions with the
    /// relations that join its quotations to it, and each record they join.
    pub fn live_reads(&self) -> BTreeSet<LiveRead> {
        let mut reads = BTreeSet::from([LiveRead::Projects]);
        reads.extend(self.conversation_records.clone());
        let session = |project: &ProjectRecord| LiveRead::SessionPrincipals {
            project: project.clone(),
            session: self.session.clone(),
        };
        reads.extend(self.projects.iter().map(session));
        for h in &self.holdings {
            reads.extend(h.live_reads());
            reads.extend(
                h.asked_by().filter(|(r, to)| self.person.asked(r, to)).map(|(r, _)| LiveRead::AnswersTo(r.id)),
            );
            if h.is_own_thread() {
                reads.insert(LiveRead::IntentionsAssignedTo(h.principal));
            }
            let about = h.sections.iter().flat_map(|s| &s.records).filter_map(|r| r.about);
            reads.extend(about.filter_map(|task| self.cited.about_record(task)).map(LiveRead::AboutTask));
        }
        // Those with no task on hold too: a hold put on a task of one of them brings it into view.
        if !self.retired.is_empty() {
            reads.insert(LiveRead::TasksAssignedToAny(self.retired.clone()));
        }
        reads.extend(self.left_on_hold.iter().flat_map(Holding::live_hold_reasons));
        reads.extend(
            self.assigned.iter().flat_map(|id| [LiveRead::AssignedIntention(*id), LiveRead::QuotationsOf(*id)]),
        );
        reads.extend(self.quoted.iter().map(|id| LiveRead::Quotation(*id)));
        reads
    }

    /// The document, its rows' paths following `page`, the page's address: a group for each active
    /// principal, then one for each retired principal that left tasks on hold, which holds those.
    /// With no active principal, its first line says which the session is: one no principal was
    /// ever bound to, which is told how its agent names itself, or one whose principals have all
    /// retired, which has had agents and is told nothing of naming one.
    pub fn document(&self, page: &str) -> Document {
        let mut lines = self.person.lines();
        if self.holdings.is_empty() {
            let which = if self.retired.is_empty() { NEVER_BOUND } else { ALL_RETIRED };
            lines.insert(0, which.into());
        }
        let sections = vec![self.active_intentions()];
        let companion = Some(format!("{page}{}", Route::Session(self.session.clone()).hash()));
        let grouped = || self.holdings.iter().chain(&self.left_on_hold);
        let principals = grouped().map(|h| self.group(h, page)).collect();
        let mut document =
            Document { title: TITLE.into(), page: Some(page.into()), companion, lines, sections, principals };
        fit::within_budget(&mut document, |g, kind| grouped().nth(g).and_then(|h| self.more(h, kind)));
        document
    }

    /// The section of the session's active intentions, shown whether or not it holds any: its rows,
    /// or the line saying there are none, and how many could not be read.
    fn active_intentions(&self) -> List {
        let mut lines = Vec::new();
        if self.intentions.is_empty() && self.unreadable_intentions == 0 {
            lines.push(NO_INTENTIONS.into());
        }
        if self.unreadable_intentions > 0 {
            let n = self.unreadable_intentions;
            lines.push(plain(
                &format!("fwd could not read {n} of the intentions assigned to this session."),
                LINE_LIMIT,
            ));
        }
        ListKind::ActiveIntentions.list(lines, self.intentions.clone())
    }

    /// The page's own list of what the list `kind` of `h` holds, where the page has one that lists
    /// all of it: the questions asked of the person, on their Questions page in `h`'s project, when
    /// every one of them is in that project, which is all that page lists. No page lists what one
    /// principal holds or what it asked others.
    fn more(&self, h: &Holding, kind: ListKind) -> Option<String> {
        let me = self.person.principal_in(h.project.record).filter(|_| kind == ListKind::WaitsOnYou)?;
        let mut waiting =
            h.asked_by().filter(|(r, to)| self.person.asked(r, to) && !self.person.answered.contains(&r.id));
        if waiting.any(|(r, _)| r.project.record != h.project.record) {
            return None;
        }
        let theirs = Route::Questions { question: None, whose: Some(me.to_base64()), scope: None };
        Some(page_path(h.project.uuid, &theirs))
    }

    fn group(&self, h: &Holding, page: &str) -> Group {
        let section = |kind| h.sections.iter().find(|s| s.kind == kind);
        let mut waits_on_you = Vec::new();
        let mut waits_on_others = Vec::new();
        for (r, to) in h.asked_by().filter(|(r, _)| !self.person.answered.contains(&r.id)) {
            if self.person.asked(r, to) {
                waits_on_you.push(self.ask_row(h, r, Asked::You, page));
            } else {
                waits_on_others.push(self.ask_row(h, r, Asked::To(to), page));
            }
        }
        let mut active: Vec<Row> = h.asked_of().map(|(r, from)| self.ask_row(h, r, Asked::From(from), page)).collect();
        let (mut backlog, mut on_hold) = (Vec::new(), Vec::new());
        for (r, status) in h.assigned() {
            let list = match status.listed_as() {
                Some(ListedAs::Active) => &mut active,
                Some(ListedAs::Backlog) => &mut backlog,
                Some(ListedAs::OnHold) => &mut on_hold,
                // No finished task is among those assigned.
                None => continue,
            };
            list.push(self.task_row(h, r, status, page));
        }
        let unreadable = |kind, noun| {
            section(kind)
                .map(|s| s.unreadable.len())
                .filter(|n| *n > 0)
                .map(|n| plain(&format!("fwd could not read {n} {noun}."), LINE_LIMIT))
        };
        let lists = [
            (ListKind::WaitsOnYou, waits_on_you, Vec::new()),
            // A task that could not be read is in none of the three lists of tasks, and is said
            // under the first of them.
            (
                ListKind::ActiveTasks,
                active,
                [
                    unreadable(SectionKind::AskedOfYou, "of the questions asked of it"),
                    unreadable(SectionKind::Assigned, "of the tasks assigned to it"),
                ]
                .into_iter()
                .flatten()
                .collect(),
            ),
            (ListKind::Backlog, backlog, Vec::new()),
            (ListKind::OnHold, on_hold, Vec::new()),
            (
                ListKind::WaitsOnOthers,
                waits_on_others,
                unreadable(SectionKind::YouAsked, "of the questions it asked, so whom they ask is not known")
                    .into_iter()
                    .collect(),
            ),
        ];
        let sections: Vec<List> = lists
            .into_iter()
            .filter(|(_, rows, lines)| !rows.is_empty() || !lines.is_empty())
            .map(|(kind, records, lines)| kind.list(lines, records))
            .collect();
        let own_thread = h.is_own_thread();
        Group {
            id: h.principal,
            title: plain(&h.handle, TITLE_LIMIT),
            own_thread,
            tags: self.group_tags(h, own_thread),
            lines: Vec::new(),
            sections,
        }
    }

    /// A group's tags: what the principal is, its project, for a subagent what it is doing (the
    /// first task it has in progress, which a task on hold is not) and how many active tasks it
    /// has, so that its group says what it works on before any section does, and its unread
    /// notifications.
    fn group_tags(&self, h: &Holding, own_thread: bool) -> Vec<Tag> {
        let mut tags = vec![Tag::plain(&h.role_word()), Tag::plain(&h.project.name)];
        if !own_thread {
            let doing = h.assigned().find(|(_, status)| *status == TaskStatus::InProgress);
            tags.extend(doing.map(|(r, _)| Tag::plain(&self.cited.plain(&r.title))));
            let active = h.assigned().filter(|(_, status)| status.listed_as() == Some(ListedAs::Active)).count();
            tags.push(Tag::plain(&match active {
                0 => "no active tasks".to_string(),
                1 => "1 active task".to_string(),
                several => format!("{several} active tasks"),
            }));
        }
        let unread = h.sections.iter().find(|s| s.kind == SectionKind::Unread).map_or(0, |s| s.total);
        if unread > 0 {
            tags.push(Tag::plain(&format!("{unread} unread")));
        }
        tags
    }
}

impl Document {
    /// The document while the daemon is out of reach: what was last shown, saying so, and no page
    /// to open.
    pub fn out_of_reach(&self) -> Document {
        Document {
            title: TITLE.into(),
            page: None,
            companion: None,
            lines: vec![OUT_OF_REACH.into()],
            sections: self.sections.clone(),
            principals: self.principals.clone(),
        }
    }

    /// The document after a read that failed with the daemon in reach: what was last shown, saying
    /// in plain words, with no id, why it could not be read again.
    pub fn unreadable(&self, error: &anyhow::Error) -> Document {
        let field = |cause: &(dyn std::error::Error + 'static)| {
            cause.is::<PropertyAccessError>()
                || matches!(cause.downcast_ref::<ProjectGraphError>(), Some(ProjectGraphError::Property(_)))
        };
        let why = if error.chain().any(field) {
            "a field of a record it reads could not be read"
        } else if error.chain().any(|cause| cause.is::<session_key::SessionsDisagree>()) {
            "its conversation is recorded for more than one session, and fwd does not guess which it belongs to"
        } else {
            "the daemon did not give what it asked for"
        };
        let said =
            format!("fwd could not read what this session holds: {why}. This is what it last read; it tries again.");
        Document {
            title: TITLE.into(),
            page: self.page.clone(),
            companion: self.companion.clone(),
            lines: vec![said],
            sections: self.sections.clone(),
            principals: self.principals.clone(),
        }
    }

    /// The document before anything was read: the daemon out of reach, and nothing to show but the
    /// section of the session's active intentions, which stands in every document, saying fwd
    /// cannot read them yet.
    pub fn never_read() -> Document {
        let intentions = ListKind::ActiveIntentions.list(vec![INTENTIONS_NOT_READ.into()], Vec::new());
        Document {
            title: TITLE.into(),
            page: None,
            companion: None,
            lines: Vec::new(),
            sections: vec![intentions],
            principals: Vec::new(),
        }
        .out_of_reach()
    }
}

#[cfg(test)]
mod tests;
