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
//! finishes it. No string of the document holds an id: a text's references are named (`cited`),
//! and a principal is named by its name.

mod cited;
mod fit;
mod freshness;
mod intention;
mod markdown;
mod person;
mod text;

pub use freshness::Freshness;
pub use person::{Person, Reader};
pub use text::one_line;

use crate::live_read::LiveRead;
use crate::messages::MessageParts;
use crate::model::{MessagePriority, PlacementView, PrincipalKind, TaskStatus};
use crate::naming;
use crate::project_graph::{ProjectGraph, ProjectGraphError, ProjectRecord};
use crate::reason;
use crate::route::{page_path, Route};
use crate::rules::ListedAs;
use crate::session_key;
use crate::subject;
use crate::working_set::{self, Addressee, Extent, Holding, Known, Party, Record, SectionKind, SessionHoldings};
use ankurah::property::PropertyAccessError;
use ankurah::EntityId;
use anyhow::{anyhow, Result};
use cited::Cited;
use serde::{Serialize, Serializer};
use std::collections::{BTreeSet, HashMap};
use text::{block, first_line_and_rest, plain, HOLD_REASON_LIMIT, LINE_LIMIT, TAG_LIMIT, TITLE_LIMIT};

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

/// What the tag that dates a task's or an intention's row says: when the row was last touched, the
/// later of the record's own last change and the moment it came to the session. A question's row is
/// dated by the tag that says when it was asked, and by this one once its text was edited after
/// that. Whoever draws a row may show the age alone.
pub const TOUCHED: &str = "touched";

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

/// A record, as a row that opens into its lines and its actions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Row {
    /// The record's id, unique within its list, written as its base64.
    pub id: EntityId,
    pub kind: RowKind,
    /// Plain text on one line: a task's or an intention's title; a question's first line, whole,
    /// where its text goes on after that line, and else its first words.
    pub title: String,
    /// Whether `title` is the start of the text the first of `lines` holds, cut short, as that of
    /// a question of one line is where the line is longer than its title. A reader that shows that
    /// text need not show the title above it.
    pub title_is_cut: bool,
    /// How soon a question under Waiting On You wants its answer: `now` is a blocker, which holds up
    /// the asker's work, `next` is wanted soon, and `later` is fine to answer someday (D312, "A
    /// question to a person says whether it is a blocker, wanted soon or fine to answer someday, and
    /// the Current Session page shows a blocker at a glance"); absent from any other row. The rows
    /// stand in that order.
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "priority_word")]
    pub priority: Option<MessagePriority>,
    /// The task the row is about: a question's, where it was asked about one; none for any other
    /// row.
    pub about: Option<About>,
    /// The first words of the reason of its hold, plain text on one line, for a task on hold;
    /// none for any other row, and none for a hold with no reason or a blank one. The first of `lines`
    /// gives the reason whole.
    pub hold_reason: Option<String>,
    /// What the row is tagged with, one of them, the only one with an `at`, saying when it was last
    /// touched: a question's is the tag that says when it was asked, while it stands as it was
    /// asked; a task's and an intention's, and that of a question whose text was edited since, is
    /// [`TOUCHED`], the last of its tags. How fresh that makes the row is [`Freshness::since`]'s to
    /// say, to whoever draws it.
    pub tags: Vec<Tag>,
    /// The record's own text as one Markdown block, cut where it is long, its references named,
    /// which for a question titled by its first line is the rest of its text; none for a task with
    /// no what, and none where the title holds the whole text, which `lines` never repeats.
    /// Before it, for a task on hold, a line that gives the reason of its hold;
    /// after it, why it cannot be answered, where it cannot. An intention's is its description,
    /// and for one since fulfilled or withdrawn a line saying so.
    pub lines: Vec<String>,
    /// Whose words an intention's `lines` hold and when they were written down, as its latest
    /// quotation says, kept apart from the words so that a reader can show it beside them, less
    /// prominently; none for an intention no quotation names a speaker for, and for any other
    /// record.
    pub attribution: Option<Byline>,
    /// Where the page shows it, after the page's address.
    pub path: Option<String>,
    pub actions: Vec<Action>,
}

/// `priority` as its word, as a message keeps it.
fn priority_word<S: Serializer>(priority: &Option<MessagePriority>, to: S) -> Result<S::Ok, S::Error> {
    match priority {
        Some(priority) => to.collect_str(priority),
        None => to.serialize_none(),
    }
}

/// The task a row is about, as a reader draws its lozenge on the row's own line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct About {
    /// The task's title, plain text on one line.
    pub title: String,
    /// [`Tone::Ended`] once the task is done, cancelled or rejected.
    pub tone: Option<Tone>,
    /// Where the page shows the task, after the page's address; none for one fwd cannot find.
    pub path: Option<String>,
}

/// Whose words a row holds, and the day they were last written down.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Byline {
    /// The speaker's display name, plain text on one line.
    pub by: String,
    /// The day, as `YYYY-MM-DD` in this machine's time zone.
    pub at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RowKind {
    Ask,
    Task,
    Intention,
}

/// A short label beside a title.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Tag {
    /// Plain text on one line.
    pub text: String,
    pub tone: Option<Tone>,
    /// The instant the label dates, in UTC (`2026-11-13T21:52:49Z`), which a reader draws as an age
    /// by its own clock.
    pub at: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    /// It waits on the person.
    Attention,
    /// The record has ended: an intention fulfilled or withdrawn, which stays on the session until
    /// whoever holds it takes it off, so that a reader can show it apart from those still open; and
    /// the task a row is about, once it is done, cancelled or rejected.
    Ended,
}

/// What the person can do from a row: run the program `fwd` with `args`, no shell, from any
/// directory, with no session in its environment. The arguments name the project and the person's
/// principal there by its id, so the command acts as the principal the view checked; text the
/// person types goes to its standard input. `act` names the act the arguments make and `by` the
/// principal they make it as, so that a reader that makes the act itself need not read them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Action {
    pub label: String,
    pub args: Vec<String>,
    pub input: Option<Input>,
    pub act: Act,
    /// The person's principal in the record's project, written as its base64, which `args` name
    /// after `--as`.
    pub by: EntityId,
}

/// Which act an action makes, of the record its row shows, with what `args` give it beyond the
/// person's text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Act {
    /// A reply to the question, in its thread (`fwd reply`).
    Answer,
    /// A comment on the intention (`intentions::respond`).
    Respond,
    /// A new title for the intention, the text the title (`intentions::reword`, given a title alone).
    Retitle,
    /// The intention withdrawn, the text why (`intentions::withdraw`).
    Withdraw,
    /// The intention taken off `from`, the principals of the session's own thread that hold it,
    /// written as their base64, the text a note (`intentions::unassign_from`).
    Unassign { from: Vec<EntityId> },
}

/// The text an action asks the person for, which goes to the command's standard input whole.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Input {
    pub prompt: String,
    pub multiline: bool,
    /// What goes to standard input in place of the person's text when they type none, where the
    /// act needs some: none where the command takes no text as it is.
    pub default: Option<String>,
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

/// The other party of a question, as the list it stands in names it.
#[derive(Clone, Copy)]
enum Asked<'a> {
    /// It asks the person.
    You,
    /// It was asked of the principal by this party.
    From(&'a Party),
    /// The principal asked it of this addressee.
    To(&'a Addressee),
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
            if h.subject.as_deref().is_some_and(subject::is_main_thread) {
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
        let own_thread = h.subject.as_deref().is_some_and(subject::is_main_thread);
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
        let what = match (h.kind, h.role) {
            (PrincipalKind::Human, _) => "person".to_string(),
            (_, Some(role)) => role.to_string(),
            (_, None) => "agent".to_string(),
        };
        let mut tags = vec![Tag::plain(&what), Tag::plain(&h.project.name)];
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

    /// `r`, a question of `h`'s, as a row. Where its text goes on after its first line, that line
    /// is its title, whole, and the rest its line, so that a question written as a line and what
    /// explains it reads as a title over a description; one whose first line is longer than a
    /// title takes, and one of a single line, is titled by its first words, its references named,
    /// a cut of its text where that is longer. It carries the task it was asked about, where it was
    /// asked about one, and it is answerable where it asks the person and they have a principal of
    /// their own where it is. It is dated by when it was last touched, the later of its asking and
    /// the last edit of its text: an edit of a question's text amends the same record, so it is a
    /// touch of it (D289, "A record is amended when its detail, nuance or framing changes, and
    /// superseded only when its identity changes; supersession is never a way to keep history").
    /// While it stands as it was asked, the tag that says whom it asks gives that time; once its
    /// text was edited, that tag gives none, so that no asking is dated by an edit, and the row's
    /// last tag says when it was edited ([`TOUCHED`]).
    fn ask_row(&self, h: &Holding, r: &Record, asked: Asked<'_>, page: &str) -> Row {
        let first_line = r
            .text
            .as_deref()
            .and_then(first_line_and_rest)
            .map(|(first, rest)| (one_line(&self.cited.plain(first)), rest))
            .filter(|(first, _)| first.chars().count() <= TITLE_LIMIT);
        let (title, body, titled_by_first_line) = match first_line {
            Some((first, rest)) => (first, Some(rest), true),
            None => {
                let first_words = |text: &str| reason::first_words(&self.cited.plain(text), reason::NAME_WORDS);
                let title = r.text.as_deref().map_or_else(|| self.cited.plain(&r.title), first_words);
                (title, r.text.as_deref(), false)
            }
        };
        let edited = r.changed.filter(|edited| r.created.is_none_or(|asked| asked < *edited));
        let at = r.created.filter(|_| edited.is_none()).map(crate::calendar::instant_utc);
        let tag = match asked {
            Asked::You => Tag { text: "asked".into(), tone: Some(Tone::Attention), at },
            Asked::From(party) => Tag::dated(&format!("from {}", self.name(party.id)), at),
            Asked::To(Addressee::Principal(party)) => Tag::dated(&format!("to {}", self.name(party.id)), at),
            Asked::To(Addressee::Name(name)) => Tag::dated(&format!("to {}", naming::bare(name)), at),
            Asked::To(Addressee::NoOne) => Tag::dated("to no one in particular", at),
        };
        let (actions, why_not) = match (asked, self.person.principal_in(r.project.record)) {
            (Asked::You, Some(me)) => (vec![answer(r, me)], None),
            (Asked::You, None) => (Vec::new(), self.person.cannot_answer(r)),
            _ => (Vec::new(), None),
        };
        let mut row = self.row(h, r, RowKind::Ask, &title, body, vec![tag], page);
        row.priority = r.priority.filter(|_| matches!(asked, Asked::You));
        // A text that could be read is the row's line unless the title, its first words, holds it
        // whole; why it cannot be answered comes after.
        row.title_is_cut = !titled_by_first_line && r.text.is_some() && !row.lines.is_empty();
        row.about = r.about.map(|task| self.cited.about(task));
        row.tags.extend(edited.map(Tag::touched));
        row.lines.extend(why_not);
        row.actions = actions;
        row
    }

    /// `r`, a task assigned to `h`'s principal, as a row tagged by its status. One on hold stands
    /// under a heading that says so, and no tag of its says it again: the row carries the first words of
    /// the reason of its hold ([`Row::hold_reason`]), its references named, and a line before its own
    /// text gives the reason whole; a hold with no reason, or a blank one, has neither. Its last tag says
    /// when it was last touched: when it last changed, which is no earlier than its assignment to the
    /// principal.
    fn task_row(&self, h: &Holding, r: &Record, status: TaskStatus, page: &str) -> Row {
        let reason = match status {
            TaskStatus::OnHold => r.hold_reason().map(str::trim).filter(|reason| !reason.is_empty()),
            _ => None,
        };
        let tags = match status {
            TaskStatus::OnHold => Vec::new(),
            status => vec![Tag::plain(&status_words(status))],
        };
        let mut row = self.row(h, r, RowKind::Task, &self.cited.plain(&r.title), r.text.as_deref(), tags, page);
        row.hold_reason = reason.map(|reason| plain(&self.cited.plain(reason), HOLD_REASON_LIMIT));
        let why = reason.and_then(|reason| block(&self.cited.markdown(&format!("On hold: {reason}"), page)));
        if let Some(why) = why {
            row.lines.insert(0, why);
        }
        row.tags.extend(r.changed.map(Tag::touched));
        row
    }

    /// A row of `r`, of `h`'s, with `title` and `tags`: the record's project named when it is not
    /// `h`'s, and `text`, the record's own, as its line, unless the title holds it whole; where its
    /// text could not be read, and `text` is none, a line says so.
    #[allow(clippy::too_many_arguments)]
    fn row(
        &self,
        h: &Holding,
        r: &Record,
        kind: RowKind,
        title: &str,
        text: Option<&str>,
        mut tags: Vec<Tag>,
        page: &str,
    ) -> Row {
        if r.project.record != h.project.record {
            tags.push(Tag::plain(&format!("in {}", r.project.name)));
        }
        let title = plain(title, TITLE_LIMIT);
        let lines = match text {
            None => vec!["Its text could not be read.".into()],
            Some(text) if one_line(&self.cited.plain(text)) == title => Vec::new(),
            Some(text) => block(&self.cited.markdown(text, page)).into_iter().collect(),
        };
        Row {
            id: r.id,
            kind,
            title,
            title_is_cut: false,
            priority: None,
            about: None,
            hold_reason: None,
            tags,
            lines,
            attribution: None,
            path: r.route.as_ref().map(|route| page_path(r.project.uuid, route)),
            actions: Vec::new(),
        }
    }

    /// The name of the principal `id`, without its id where fwd cannot find it.
    fn name(&self, id: EntityId) -> String {
        self.names.get(&id).cloned().unwrap_or_else(|| NOT_FOUND.into())
    }
}

/// Answer, on a question asked of the person: a reply in its thread, in the person's words on
/// standard input (the text `-`), made as `me`, the person's principal in the question's project.
fn answer(question: &Record, me: EntityId) -> Action {
    let words = Input { prompt: "Your answer".into(), multiline: true, default: None };
    let reply = ["reply".to_string(), question.id.to_base64(), "-".into()];
    pane_action(Act::Answer, "Answer", &question.project, me, &reply, words)
}

/// The action `act`, labelled `label`, that runs `command` in `project` as `by`, the person's
/// principal there, saying nothing when it succeeds and one line on standard error when it fails
/// (`--format pane`), with the text `input` asks for on standard input.
fn pane_action(
    act: Act,
    label: &str,
    project: &ProjectRecord,
    by: EntityId,
    command: &[String],
    input: Input,
) -> Action {
    let mut args: Vec<String> = ["--project", &project.uuid.to_string(), "--as", &by.to_base64(), "--format", "pane"]
        .into_iter()
        .map(str::to_string)
        .collect();
    args.extend(command.iter().cloned());
    Action { label: label.into(), args, input: Some(input), act, by }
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
    fn list(self, lines: Vec<String>, records: Vec<Row>) -> List {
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

impl Tag {
    fn plain(text: &str) -> Tag {
        Tag { text: plain(text, TAG_LIMIT), tone: None, at: None }
    }

    fn dated(text: &str, at: Option<String>) -> Tag {
        Tag { at, ..Tag::plain(text) }
    }

    /// The tag that says a row was last touched at `at`, in milliseconds since the epoch
    /// ([`TOUCHED`]).
    fn touched(at: i64) -> Tag {
        Tag::dated(TOUCHED, Some(crate::calendar::instant_utc(at)))
    }
}

/// A task's status as a person reads it, as a task's row is tagged by it: `in progress`, not
/// `in_progress`.
pub fn status_words(status: TaskStatus) -> String {
    status.to_string().replace('_', " ")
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
