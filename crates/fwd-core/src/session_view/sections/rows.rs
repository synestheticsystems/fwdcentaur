//! A row of the view: the title, tags, lines and actions a record is shown by, and how a question or
//! a task of the session's principals becomes one. An intention becomes one in `intention`, and a
//! memory in `memory`.

use crate::fading;
use crate::model::{MessagePriority, TaskStatus};
use crate::naming;
use crate::project_graph::ProjectRecord;
use crate::route::page_path;
use crate::session_view::action::{pane_action, Act, Action, Input};
use crate::session_view::text::{
    block, first_line_and_rest, one_line, opening_words, plain, HOLD_REASON_LIMIT, QUESTION_TITLE_LIMIT, TAG_LIMIT,
    TITLE_LIMIT,
};
use crate::session_view::{Held, NOT_FOUND};
use crate::working_set::{Addressee, Party, Record};
use ankurah::EntityId;
use serde::{Serialize, Serializer};

/// What the tag that dates a task's, an intention's or a memory's row says: when the row was last
/// touched, the later of the record's own last change and the moment it came to the session; for a
/// memory, the later of that moment and its last use by an agent of the session. A question's row
/// is dated by the tag that says when it was asked, and by this one once its text was edited after
/// that. Whoever draws a row may show the age alone.
pub const TOUCHED: &str = "touched";

/// A record, as a row that opens into its lines and its actions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Row {
    /// The record's id, unique within its list, written as its base64.
    pub id: EntityId,
    pub kind: RowKind,
    /// Plain text on one line: a task's, an intention's or a memory's title; a question's first
    /// line, whole, where its text goes on after that line, and else its text, whole where it takes
    /// 120 characters or fewer and cut after a word where it is longer.
    pub title: String,
    /// Whether the first of `lines` gives the text `title` is taken from, so that a reader that
    /// shows that line need not show the title above it: where the title is the start of the text,
    /// cut short, as that of a question of one line is where the line is longer than its title; and
    /// where it holds the whole of a question that cites a record with a page, which the line links
    /// and the title only names.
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
    /// The agent of the session whose row it is. None where that tells nothing: in a list that holds
    /// the rows of the session's own thread alone, and under the agent's own name
    /// ([`AgentWork`](super::AgentWork)); and none on an intention's row. A memory's gives the
    /// subagents it is attached to, and none where it is attached to the session's own thread,
    /// whatever the rows beside it give.
    pub agent: Option<RowAgent>,
    /// The first words of the reason of its hold, plain text on one line, for a task on hold;
    /// none for any other row, and none for a hold with no reason or a blank one. The first of `lines`
    /// gives the reason whole.
    pub hold_reason: Option<String>,
    /// What the row is tagged with, one of them, the only one with an `at`, saying when it was last
    /// touched, where that could be read: a question's is the tag that says when it was asked,
    /// while it stands as it was asked; a task's, an intention's and a memory's, and that of a
    /// question whose text was edited since, is [`TOUCHED`], the last of its tags.
    pub tags: Vec<Tag>,
    /// How old it is to the session, in the session's active hours, with the moment that is counted from:
    /// the one its dated tag gives, and for a question the last reply to it by an agent of the session
    /// where that is later. None where no such moment could be read. How fresh the age makes the row is
    /// `Freshness::of_age`'s to say, to whoever draws it.
    pub age: Option<RowAge>,
    /// The record's own text as one Markdown block, cut where it is long, its references named,
    /// which for a question titled by its first line is the rest of its text; none for a task with
    /// no what, and none where the title holds the whole text, unless it is a question's that cites
    /// a record with a page: its line then holds the link, which a title cannot, and `title_is_cut`
    /// says that it takes the title's place. Before it, for a task on hold, a line that gives the
    /// reason of its hold; after it, why it cannot be answered, where it cannot. An intention's is
    /// its description, and for one since fulfilled or withdrawn a line saying so. A memory's are its
    /// description, where it has one, then why it was written down, `Why: ` before it.
    pub lines: Vec<String>,
    /// Whose words an intention's `lines` hold and when they were written down, as its latest
    /// quotation says, or who wrote a memory down and when, kept apart from the words so that a
    /// reader can show it beside them, less prominently; none for an intention no quotation names a
    /// speaker for, and for a question or a task.
    pub attribution: Option<Byline>,
    /// The names of the principals of the session's own thread that hold an intention, each once,
    /// plain text on one line, for a reader to say whom an act on it reached; none for any other
    /// record.
    pub holders: Option<Vec<String>>,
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
    /// The task's present id, for the page, whose lozenge opens the task by it; none for one fwd cannot
    /// find. It is never printed.
    #[serde(skip)]
    pub id: Option<EntityId>,
    /// The task's title, plain text on one line.
    pub title: String,
    /// [`Tone::Ended`] once the task is done, cancelled or rejected.
    pub tone: Option<Tone>,
    /// Where the page shows the task, after the page's address; none for one fwd cannot find.
    pub path: Option<String>,
}

/// The agent of the session whose row a row is, or the agents a memory is attached to, as a reader
/// draws them in one small muted lozenge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RowAgent {
    /// The agent's name, plain text on one line; of several agents that a memory is attached to, how
    /// many they are, `2 agents`.
    pub name: String,
    /// How the row is the agent's, in words, for a reader to give with the name: `asked by
    /// impl-sam` on a question it asked, which waits on someone, `asked of impl-sam` on one it was
    /// asked or, as a triage agent, answers first for, which stands among the active tasks,
    /// `assigned to impl-sam` on a task, and `attached to impl-sam and impl-tide` on a memory, with
    /// the name of each agent it is attached to, once.
    pub whose: String,
}

/// How old what a row shows is to the session: counted in the session's active hours, and so never by how
/// long ago anything was (`crate::fading`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RowAge {
    /// How many active hours of the session have begun since the hour of `last_use`: 0 from that hour until
    /// the session's next active one, whenever that comes.
    pub active_hours: usize,
    /// When the session last used it, in UTC (`2026-11-13T21:52:49Z`), from which its age is counted.
    pub last_use: String,
}

/// Whose words a row holds, and the day they were last written down.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Byline {
    /// The display name of an intention's speaker, or the name of a memory's writer, plain text on
    /// one line.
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
    Memory,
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

impl Tag {
    pub(in crate::session_view) fn plain(text: &str) -> Tag {
        Tag { text: plain(text, TAG_LIMIT), tone: None, at: None }
    }

    fn dated(text: &str, at: Option<String>) -> Tag {
        Tag { at, ..Tag::plain(text) }
    }

    /// The tag that names `project`, a record's own, on its row in a list whose agents' project is
    /// `home`: none where the two are one, and one on every row where the agents have no one
    /// project.
    pub(in crate::session_view) fn of_project(project: &ProjectRecord, home: Option<&ProjectRecord>) -> Option<Tag> {
        let elsewhere = home.is_none_or(|home| home.record != project.record);
        elsewhere.then(|| Tag::plain(&format!("in {}", project.name)))
    }

    /// The tag that says a row was last touched at `at`, in milliseconds since the epoch
    /// ([`TOUCHED`]).
    pub(in crate::session_view) fn touched(at: i64) -> Tag {
        Tag::dated(TOUCHED, Some(crate::calendar::instant_utc(at)))
    }
}

/// A task's status as a person reads it, as a task's row is tagged by it: `in progress`, not
/// `in_progress`.
pub fn status_words(status: TaskStatus) -> String {
    status.to_string().replace('_', " ")
}

/// The other party of a question, as the list it stands in names it.
#[derive(Clone, Copy)]
pub(super) enum Asked<'a> {
    /// It asks the person.
    You,
    /// It was asked of an agent of the session by this party.
    From(&'a Party),
    /// An agent of the session asked it of this addressee.
    To(&'a Addressee),
}

impl Held {
    /// `r`, a question, as a row of a list whose agents' project is `home`. Where its text goes on
    /// after its first line, that line is its title, whole, and the rest its line, so that a
    /// question written as a line and what explains it reads as a title over a description; one
    /// whose first line is longer than a title takes, and one of a single line, is titled by its
    /// text, its references named, up to the last word that ends within [`QUESTION_TITLE_LIMIT`]
    /// characters, a cut of its text where that is longer. Such a question's text is its line where
    /// the title is a cut of it, and also where the title holds it whole but it cites a record that
    /// has a page, since a title is plain text and holds no link. It carries the task it was asked
    /// about, where it was asked about one, and it is answerable where it asks the person and they
    /// have a principal of their own where it is. It is dated by when it was last touched, the later
    /// of its asking and the last edit of its text: an edit of a question's text amends the same
    /// record, so it is a touch of it (D289, "A record is amended when its detail, nuance or framing
    /// changes, and superseded only when its identity changes; supersession is never a way to keep
    /// history"). While it stands as it was asked, the tag that says whom it asks gives that time;
    /// once its text was edited, that tag gives none, so that no asking is dated by an edit, and the
    /// row's last tag says when it was edited ([`TOUCHED`]).
    pub(super) fn ask_row(&self, home: Option<&ProjectRecord>, r: &Record, asked: Asked<'_>, page: &str) -> Row {
        let first_line = r
            .text
            .as_deref()
            .and_then(first_line_and_rest)
            .map(|(first, rest)| (one_line(&self.cited.plain(first)), rest))
            .filter(|(first, _)| first.chars().count() <= TITLE_LIMIT);
        let (title, body, titled_by_first_line) = match first_line {
            Some((first, rest)) => (first, Some(rest), true),
            None => {
                let opening = |text: &str| opening_words(&self.cited.plain(text), QUESTION_TITLE_LIMIT);
                let title = r.text.as_deref().map_or_else(|| self.cited.plain(&r.title), opening);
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
        let (actions, why_not) = match (asked, self.records.person.principal_in(r.project.record)) {
            (Asked::You, Some(me)) => (vec![answer(r, me)], None),
            (Asked::You, None) => (Vec::new(), self.records.person.cannot_answer(r)),
            _ => (Vec::new(), None),
        };
        let mut row = self.row(home, r, RowKind::Ask, &title, body, vec![tag], page);
        row.priority = r.priority.filter(|_| matches!(asked, Asked::You));
        // A text that could be read is the row's line, in the title's place, unless the title, its
        // opening, holds it whole and the text links nothing; why it cannot be answered comes after.
        row.age = self.age(self.records.last_use(r));
        row.title_is_cut = !titled_by_first_line && r.text.is_some() && !row.lines.is_empty();
        row.about = r.about.map(|task| self.cited.about(task));
        row.tags.extend(edited.map(Tag::touched));
        row.lines.extend(why_not);
        row.actions = actions;
        row
    }

    /// `r`, an assigned task, as a row of a list whose agents' project is `home`, tagged by its
    /// status. One on hold stands under a heading that says so, and no tag of its says it again: the
    /// row carries the first words of the reason of its hold ([`Row::hold_reason`]), its references
    /// named, and a line before its own text gives the reason whole; a hold with no reason, or a
    /// blank one, has neither. Its last tag says when it was last touched: when it last changed, which
    /// is no earlier than its assignment to the principal.
    pub(super) fn task_row(&self, home: Option<&ProjectRecord>, r: &Record, status: TaskStatus, page: &str) -> Row {
        let reason = match status {
            TaskStatus::OnHold => r.hold_reason().map(str::trim).filter(|reason| !reason.is_empty()),
            _ => None,
        };
        let tags = match status {
            TaskStatus::OnHold => Vec::new(),
            status => vec![Tag::plain(&status_words(status))],
        };
        let mut row = self.row(home, r, RowKind::Task, &self.cited.plain(&r.title), r.text.as_deref(), tags, page);
        row.hold_reason = reason.map(|reason| plain(&self.cited.plain(reason), HOLD_REASON_LIMIT));
        let why = reason.and_then(|reason| block(&self.cited.markdown(&format!("On hold: {reason}"), page)));
        if let Some(why) = why {
            row.lines.insert(0, why);
        }
        row.tags.extend(r.changed.map(Tag::touched));
        row.age = self.age(self.records.last_use(r));
        row
    }

    /// A row of `r` with `title` and `tags`: the record's project named when it is not `home`,
    /// which is none where the list's agents have no one project, and `text`, the record's own, as
    /// its line, unless the title holds it whole; a question's that links a record stays its line
    /// then too, since it can take the title's place ([`Row::title_is_cut`]), as no task's text does.
    /// Where its text could not be read, and `text` is none, a line says so.
    #[allow(clippy::too_many_arguments)]
    fn row(
        &self,
        home: Option<&ProjectRecord>,
        r: &Record,
        kind: RowKind,
        title: &str,
        text: Option<&str>,
        mut tags: Vec<Tag>,
        page: &str,
    ) -> Row {
        tags.extend(Tag::of_project(&r.project, home));
        let title = plain(title, TITLE_LIMIT);
        let says_no_more = |text: &str| {
            one_line(&self.cited.plain(text)) == title && !(kind == RowKind::Ask && self.cited.links(text))
        };
        let lines = match text {
            None => vec!["Its text could not be read.".into()],
            Some(text) if says_no_more(text) => Vec::new(),
            Some(text) => block(&self.cited.markdown(text, page)).into_iter().collect(),
        };
        Row {
            id: r.id,
            kind,
            title,
            title_is_cut: false,
            priority: None,
            about: None,
            agent: None,
            hold_reason: None,
            tags,
            age: None,
            lines,
            attribution: None,
            holders: None,
            path: r.route.as_ref().map(|route| page_path(r.project.uuid, route)),
            actions: Vec::new(),
        }
    }

    /// The age of a row whose record the session last used at `last_use`, in milliseconds since the epoch; none
    /// where that is not known.
    pub(in crate::session_view) fn age(&self, last_use: Option<i64>) -> Option<RowAge> {
        let last_use = last_use?;
        let active_hours = fading::age(last_use, &self.hours);
        Some(RowAge { active_hours, last_use: crate::calendar::instant_utc(last_use) })
    }

    /// The name of the principal `id`, without its id where fwd cannot find it.
    pub(in crate::session_view) fn name(&self, id: EntityId) -> String {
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
