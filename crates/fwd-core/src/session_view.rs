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
//! its own thread, of any project, read as `fwd prime` reads them (`intentions::assigned_to`), each
//! with what the person can do with it, so that they can answer an intention, correct it or cross
//! it out where they read it, and the agents that hold it hear at once. Then
//! the principals bound to the session's own thread, in every project, then those bound to its
//! subagents, each by project name, then by name, read by the one working-set read `fwd prime`
//! makes (`working_set`), so that the two cannot disagree about what a session holds. For each
//! principal, in this order: what waits on the person, the open questions it asked them that they
//! have not answered in the question's thread, as the page's Waiting on you counts a question; what
//! it is working on, the questions asked of it and then the tasks assigned to it; and what waits on
//! others, the open questions it asked of anyone else or of no one in particular. Its unread
//! notifications are counted on its group, and the ready tasks are not in the view. No string of
//! the document holds an id: a text's references are named (`cited`), and a principal is named by
//! its name.

mod cited;
mod fit;
mod markdown;
mod person;
mod text;

pub use person::{Person, Reader};
pub use text::one_line;

use crate::decision_log::date;
use crate::intentions::{self, Parts};
use crate::live_read::LiveRead;
use crate::model::{PlacementView, PrincipalKind, PrincipalView, TaskStatus};
use crate::naming;
use crate::project_graph::{Followed, ProjectGraph, ProjectGraphError, ProjectRecord, Whose};
use crate::reason;
use crate::route::{page_path, Route};
use crate::subject;
use crate::working_set::{self, Addressee, Extent, Holding, Known, Party, Record, SectionKind};
use ankurah::property::PropertyError;
use ankurah::EntityId;
use ankurah_commons::records::ClosedView;
use anyhow::{anyhow, Result};
use cited::Cited;
use serde::Serialize;
use std::collections::{BTreeSet, HashMap};
use text::{block, plain, unpaged_block, LINE_LIMIT, TAG_LIMIT, TITLE_LIMIT};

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
    /// What is said of the whole view: that no principal is bound to the session yet, that the
    /// daemon is out of reach or a read failed, what keeps the reader from answering, and groups
    /// left out.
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
    /// Its role, its project, for a subagent the task it has in progress, and how many unread
    /// notifications it has, when it has any.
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
    /// The questions asked of the principal, then the tasks assigned to it.
    Holds,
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
}

/// A record, as a row that opens into its lines and its actions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Row {
    /// The record's id, unique within its list, written as its base64.
    pub id: EntityId,
    pub kind: RowKind,
    /// Plain text on one line.
    pub title: String,
    /// Whether `title` is the start of the text the first of `lines` holds, cut short, as a
    /// question's is where its text is longer than its title. A reader that shows that text need
    /// not show the title above it.
    pub title_is_cut: bool,
    pub tags: Vec<Tag>,
    /// The record's own text as one Markdown block, cut where it is long, its references named;
    /// none for a task with no what, and none where the title holds the whole text, which `lines`
    /// never repeats. Then why it cannot be answered, where it cannot. An intention's is its
    /// description, and for one since fulfilled or withdrawn a line saying so.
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
    /// whoever holds it takes it off, so that a reader can show it apart from those still open.
    Ended,
}

/// What the person can do from a row: run the program `fwd` with `args`, no shell, from any
/// directory, with no session in its environment. The arguments name the project and the person's
/// principal there by its id, so the command acts as the principal the view checked; text the
/// person types goes to its standard input. A reader that makes fwd's acts itself, as the page
/// does, makes `act` as `by` instead, the same principal, without reading the arguments.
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
    /// The Claude Code session's id.
    pub session: String,
    /// Those of the session's own thread first, then its subagents'
    /// ([`working_set::read_session`]).
    pub holdings: Vec<Holding>,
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
    /// The ids [`intentions::assigned_to`] gives for the principals of the session's own thread,
    /// read or not, whose changes the view listens to.
    assigned: Vec<EntityId>,
    /// The records joined to those intentions, their quotations, which say whose words each holds,
    /// whose changes the view listens to ([`intentions::joined_to`]).
    quoted: Vec<EntityId>,
}

/// What a working set is read for the view: no ready tasks, and the unread notifications counted
/// rather than listed.
fn extent() -> Extent {
    Extent {
        sections: vec![SectionKind::AskedOfYou, SectionKind::YouAsked, SectionKind::Assigned, SectionKind::Unread],
        ready_in: None,
        ready: 0,
        unread: 0,
    }
}

/// Reads what the view of the Claude Code session `session` is drawn from, for the person `reader`
/// names, through `graph`, any project's graph of the node. The projects and their principals are
/// read once.
pub async fn read(graph: &ProjectGraph, session: &str, reader: Reader<'_>) -> Result<Held> {
    let known = Known::read(graph).await?;
    let mut person = Person::resolve(&known, reader);
    let holdings = working_set::read_session(graph, &known, session, &extent()).await?;
    let waiting: Vec<EntityId> =
        holdings.iter().flat_map(Holding::asked_by).filter(|(r, to)| person.asked(r, to)).map(|(r, _)| r.id).collect();
    for question in waiting {
        let answers = graph.answers_to(question).await?;
        // An answer whose author cannot be read is not known to be the person's.
        if answers.iter().any(|m| m.author().is_ok_and(|author| person.is(EntityId::from(author)))) {
            person.answered.insert(question);
        }
    }
    let here = known
        .projects
        .iter()
        .find(|(project, _)| project.record == graph.record())
        .map(|(project, _)| project.uuid)
        .ok_or_else(|| anyhow!("the node holds no record of the project the view joined through"))?;
    let records = holdings.iter().flat_map(|h| h.sections.iter().flat_map(|s| &s.records));
    let texts = records.flat_map(|r| [Some(r.title.as_str()), r.text.as_deref()]).flatten();
    let cited = Cited::read(graph, here, texts).await?;
    let names =
        known.projects.iter().flat_map(|(_, all)| all).filter_map(|p| Some((p.id(), p.handle().ok()?))).collect();
    let projects = known.projects.into_iter().map(|(project, _)| project).collect();
    // Each intention once, with every principal of the session's own thread that holds it, whom
    // its row's "Not for this session" takes it off.
    let mut found: Vec<Assignment> = Vec::new();
    let own_thread = holdings.iter().filter(|h| h.subject.as_deref().is_some_and(subject::is_main_thread));
    for h in own_thread {
        let there = graph.graph_of_project(&h.project);
        for (id, followed) in intentions::assigned_to(&there, h.principal).await? {
            match found.iter_mut().find(|a| a.id == id) {
                Some(a) => a.holding.push(h.principal),
                None => {
                    let read_in = h.project.clone();
                    found.push(Assignment { id, there: there.clone(), read_in, followed, holding: vec![h.principal] })
                }
            }
        }
    }
    let (mut intentions, mut unreadable_intentions) = (Vec::new(), 0);
    let (mut assigned, mut quoted) = (Vec::new(), Vec::new());
    for a in found {
        assigned.push(a.id);
        let row = match &a.followed {
            Followed::Held { project, found, .. } => intention_row(&a, project, found, &person, &mut quoted).await.ok(),
            Followed::NotHeld => None,
        };
        match row {
            Some(row) => intentions.push(row),
            // Said by count in the section, as a list says what of it could not be read.
            None => unreadable_intentions += 1,
        }
    }
    Ok(Held {
        session: session.to_string(),
        holdings,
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

/// An intention assigned to principals of the session's own thread, as the read finds it: by the
/// first of them to hold it, in `there`, the graph of that one's project, `read_in`, with every one
/// of them that holds it.
struct Assignment {
    id: EntityId,
    there: ProjectGraph,
    read_in: ProjectRecord,
    followed: Followed<(PlacementView, Parts)>,
    holding: Vec<EntityId>,
}

/// The intention `assigned` found, read in its `there`, where `project` says whose it is, as a row:
/// titled by its title; its description its line, attributed to the speaker its latest quotation
/// names, by name, and the day those words were written down (`intentions::whose_words_among`); for
/// one since fulfilled or withdrawn, a line after them saying so and when, and a tag saying how it
/// ended, of the tone that marks it ended ([`Tone::Ended`]); its project's
/// name as a tag when that is not its principal's, and for one in an agent's words a tag saying
/// whose, so that the list shows which intentions no person stated; no path, since the page has
/// none for an intention yet; and what the person can do with it, with the line saying why they
/// can do no more where that is so ([`intention_actions`]). The records joined to it go to `quoted`
/// as soon as they are read, so that the view follows its quotations even when the row cannot be
/// made.
async fn intention_row(
    assigned: &Assignment,
    project: &Whose,
    record: &(PlacementView, Parts),
    person: &Person,
    quoted: &mut Vec<EntityId>,
) -> Result<Row> {
    let (there, (placement, (intention, _))) = (&assigned.there, record);
    let placed_in = match project {
        Whose::This => &assigned.read_in,
        Whose::Other(p) => p,
    };
    let joined = intentions::joined_to(there, placement.id()).await?;
    quoted.extend(&joined);
    let mut tags = Vec::new();
    if let Whose::Other(p) = project {
        tags.push(Tag::plain(&p.name));
    }
    let (mut attribution, mut speaker) = (None, None);
    if let Some((Some(said_by), recorded)) = intentions::whose_words_among(there, &joined).await? {
        let (name, kind) = match there.follow::<PrincipalView>(said_by).await? {
            Followed::Held { found, .. } => (found.display_name()?, Some(found.kind()?)),
            Followed::NotHeld => (NOT_FOUND.into(), None),
        };
        let name = plain(&name, TITLE_LIMIT);
        if kind == Some(PrincipalKind::Agent) {
            tags.push(Tag::plain(&format!("in {name}'s words")));
        }
        attribution = Some(Byline { by: name, at: date(recorded.created()?.unix_millis()) });
        speaker = Some(said_by);
    }
    let mut lines: Vec<String> = unpaged_block(&intention.description()?).into_iter().collect();
    let closed = there.component_of::<ClosedView>(placement).await?;
    let ended = intentions::outcome(closed.as_ref())?;
    if let (Some(ended), Some(closed)) = (ended, &closed) {
        let on = closed.closed()?.map(|at| format!(" on {}", date(at.unix_millis()))).unwrap_or_default();
        lines.push(format!("{ended}{on}"));
        tags.push(Tag { tone: Some(Tone::Ended), ..Tag::plain(&ended.to_string()) });
    }
    let speaking = speaker.zip(attribution.as_ref().map(|a| a.by.as_str()));
    let (actions, why_not) =
        intention_actions(person, placement.id(), placed_in, ended.is_none(), speaking, &assigned.holding);
    lines.extend(why_not);
    Ok(Row {
        id: placement.id(),
        kind: RowKind::Intention,
        title: plain(&intention.title()?, TITLE_LIMIT),
        title_is_cut: false,
        tags,
        lines,
        attribution,
        path: None,
        actions,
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
    /// The live queries whose changes can change the view: the projects, each project's principals
    /// bound to the session, each principal's working set, the threads of the questions asked of
    /// the person, the intentions assigned to the principals of the session's own thread, each of
    /// those intentions with the relations that join its quotations to it, and each record they
    /// join.
    pub fn live_reads(&self) -> BTreeSet<LiveRead> {
        let mut reads = BTreeSet::from([LiveRead::Projects]);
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
        }
        reads.extend(
            self.assigned.iter().flat_map(|id| [LiveRead::AssignedIntention(*id), LiveRead::QuotationsOf(*id)]),
        );
        reads.extend(self.quoted.iter().map(|id| LiveRead::Quotation(*id)));
        reads
    }

    /// The document, its rows' paths following `page`, the page's address.
    pub fn document(&self, page: &str) -> Document {
        let mut lines = self.person.lines();
        let sections = vec![self.active_intentions()];
        let companion = Some(format!("{page}{}", Route::Session(self.session.clone()).hash()));
        if self.holdings.is_empty() {
            let unbound = "No fwd principal is bound to this session yet. Its agent names itself with `fwd principal add <name> --role <role>`.";
            lines.insert(0, unbound.into());
            let principals = Vec::new();
            return Document { title: TITLE.into(), page: Some(page.into()), companion, lines, sections, principals };
        }
        let principals = self.holdings.iter().map(|h| self.group(h, page)).collect();
        let mut document =
            Document { title: TITLE.into(), page: Some(page.into()), companion, lines, sections, principals };
        fit::within_budget(&mut document, |g, kind| self.more(&self.holdings[g], kind));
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
        let mut holds: Vec<Row> = h.asked_of().map(|(r, from)| self.ask_row(h, r, Asked::From(from), page)).collect();
        holds.extend(h.assigned().map(|(r, status)| self.task_row(h, r, status, page)));
        let unreadable = |kind, noun| {
            section(kind)
                .map(|s| s.unreadable.len())
                .filter(|n| *n > 0)
                .map(|n| plain(&format!("fwd could not read {n} {noun}."), LINE_LIMIT))
        };
        let lists = [
            (ListKind::WaitsOnYou, waits_on_you, Vec::new()),
            (
                ListKind::Holds,
                holds,
                [
                    unreadable(SectionKind::AskedOfYou, "of the questions asked of it"),
                    unreadable(SectionKind::Assigned, "of the tasks assigned to it"),
                ]
                .into_iter()
                .flatten()
                .collect(),
            ),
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
            tags: self.group_tags(h, own_thread),
            lines: Vec::new(),
            sections,
        }
    }

    /// A group's tags: what the principal is, its project, for a subagent what it is doing (the
    /// first task it has in progress), and its unread notifications.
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
        }
        let unread = h.sections.iter().find(|s| s.kind == SectionKind::Unread).map_or(0, |s| s.total);
        if unread > 0 {
            tags.push(Tag::plain(&format!("{unread} unread")));
        }
        tags
    }

    /// `r`, a question of `h`'s, as a row: titled by its first words, its references named, a cut
    /// of its text where that is longer; dated by when it was asked; and answerable where it asks
    /// the person and they have a principal of their own where it is.
    fn ask_row(&self, h: &Holding, r: &Record, asked: Asked<'_>, page: &str) -> Row {
        let text = r.text.as_deref().map(|text| self.cited.plain(text));
        let title = text
            .as_deref()
            .map_or_else(|| self.cited.plain(&r.title), |text| reason::first_words(text, reason::NAME_WORDS));
        let at = r.created.map(crate::calendar::instant_utc);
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
        let mut row = self.row(h, r, RowKind::Ask, &title, vec![tag], page);
        // A text that could be read is the row's line unless the title, its first words, holds it
        // whole; why it cannot be answered comes after.
        row.title_is_cut = text.is_some() && !row.lines.is_empty();
        row.lines.extend(why_not);
        row.actions = actions;
        row
    }

    /// `r`, a task assigned to `h`'s principal, as a row tagged by its status.
    fn task_row(&self, h: &Holding, r: &Record, status: TaskStatus, page: &str) -> Row {
        self.row(h, r, RowKind::Task, &self.cited.plain(&r.title), vec![Tag::plain(&status_words(status))], page)
    }

    /// A row of `r`, of `h`'s, with `title` and `tags`: the record's project named when it is not
    /// `h`'s, and its own text as its line, unless the title holds it whole; where its text could
    /// not be read, a line says so.
    fn row(&self, h: &Holding, r: &Record, kind: RowKind, title: &str, mut tags: Vec<Tag>, page: &str) -> Row {
        if r.project.record != h.project.record {
            tags.push(Tag::plain(&format!("in {}", r.project.name)));
        }
        let title = plain(title, TITLE_LIMIT);
        let lines = match r.text.as_deref() {
            None => vec!["Its text could not be read.".into()],
            Some(text) if one_line(&self.cited.plain(text)) == title => Vec::new(),
            Some(text) => block(&self.cited.markdown(text, page)).into_iter().collect(),
        };
        Row {
            id: r.id,
            kind,
            title,
            title_is_cut: false,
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

/// The reason a withdrawal records when the person gives none: the choice they made, in plain
/// words, since an intention is withdrawn with a reason.
const NOT_MY_INTENTION: &str = "not my intention";

/// What the person can do from the row of the intention `intention`, placed in `placed_in`, and
/// the line that says why they can do no more, where that is so. Where they have a principal of
/// their own in its project, acting as that one: respond to it, and take it off `holding`, the
/// principals of the session's own thread that hold it; and while it is `open` and its `speaker`
/// is that very principal, retitle it and withdraw it, since only an intention's speaker changes
/// it (`intentions::reword`), so that a line says whose words it is in where they are another's,
/// or no one's. Where they have none, nothing, and a line saying why.
fn intention_actions(
    person: &Person,
    intention: EntityId,
    placed_in: &ProjectRecord,
    open: bool,
    speaker: Option<(EntityId, &str)>,
    holding: &[EntityId],
) -> (Vec<Action>, Option<String>) {
    let Some(me) = person.principal_in(placed_in.record) else {
        return (Vec::new(), person.cannot_act_on(placed_in));
    };
    let id = intention.to_base64();
    // `fwd intention <verb> <the intention> <rest>`, as `me` in its project.
    let action = |act, label: &str, verb: &str, rest: &[&str], input| {
        let command: Vec<String> = ["intention", verb, &id].iter().chain(rest).map(|w| w.to_string()).collect();
        pane_action(act, label, placed_in, me, &command, input)
    };
    let typed = |prompt: &str, multiline: bool| Input { prompt: prompt.into(), multiline, default: None };
    let mut actions = vec![action(Act::Respond, "Respond", "respond", &["-"], typed("Your response", true))];
    let mut line = None;
    match speaker {
        Some((said_by, _)) if open && said_by == me => {
            actions.push(action(Act::Retitle, "Retitle", "reword", &["--title", "-"], typed("Its new title", false)));
            let why = Input { default: Some(NOT_MY_INTENTION.into()), ..typed("Why, if you want to say", true) };
            actions.push(action(Act::Withdraw, "Not my intention", "withdraw", &["--reason", "-"], why));
        }
        Some((_, name)) if open => {
            line = Some(format!("In the words of {name}, who alone can retitle or withdraw it."))
        }
        None if open => {
            line = Some("No quotation says whose words it is in, so no one can retitle or withdraw it.".into())
        }
        _ => {}
    }
    let named: Vec<String> = holding.iter().map(EntityId::to_base64).collect();
    let mut rest: Vec<&str> = named.iter().flat_map(|p| ["--to", p.as_str()]).collect();
    rest.extend(["--note", "-"]);
    let note = typed("A note, if you want to add one", true);
    actions.push(action(Act::Unassign { from: holding.to_vec() }, "Not for this session", "unassign", &rest, note));
    (actions, line.map(|line| plain(&line, LINE_LIMIT)))
}

impl ListKind {
    fn title(self) -> &'static str {
        match self {
            ListKind::ActiveIntentions => "Active Intentions",
            ListKind::WaitsOnYou => "Waiting On You",
            ListKind::Holds => "Working On",
            ListKind::WaitsOnOthers => "Waiting On Others",
        }
    }

    fn prominence(self) -> Prominence {
        match self {
            ListKind::ActiveIntentions => Prominence::Primary,
            ListKind::WaitsOnYou | ListKind::Holds | ListKind::WaitsOnOthers => Prominence::Secondary,
        }
    }

    /// The list of this kind that shows every one of `records`, with `lines` said of it.
    fn list(self, lines: Vec<String>, records: Vec<Row>) -> List {
        List {
            section: self,
            prominence: self.prominence(),
            title: self.title().into(),
            lines,
            shown: records.len(),
            of: records.len(),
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
            cause.is::<PropertyError>()
                || matches!(cause.downcast_ref::<ProjectGraphError>(), Some(ProjectGraphError::Property(_)))
        };
        let why = if error.chain().any(field) {
            "a field of a record it reads could not be read"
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
