//! The person's view of a session: what the session holds in fwd, as one document that
//! the session's companion view draws in the page (crates/fwd-web/src/companion.rs), and a pane
//! beside the chat as its fallback (Daniel, 2026-11-13: it "must not be a wall of text, but a
//! really clean and readable list. I shouldn't even see any of the entity ids, but rather click
//! them to get more detail"). fwd owns what the view says, its order and what can be done from it,
//! so that whatever draws it knows no fwd verb and draws every section and every record the same
//! way: a section is a headed [`List`], a record a [`Row`], its title and tags, that opens into its
//! lines and its actions (docs/design/cli.md, "The person's view of a session").
//!
//! First stand the session's active intentions: those assigned to the principals bound to its own
//! thread, of any project, read as `fwd context` reads them (`intentions::assigned_to`), each with
//! what the person can do with it, so that they can answer an intention, correct it or cross it out
//! where they read it, and the agents that hold it hear at once. Then comes what the principals
//! bound to the session hold, those of its own thread and those of its subagents, in every project,
//! read by the one working-set read `fwd context` makes (`working_set`), so that the two cannot
//! disagree about what a session holds, and arranged in sections that stand once each for the whole
//! session (`sections`; D309, "On the Current Session page Waiting On You and Working On are
//! top-level sections: questions are listed by priority with a muted lozenge for who asks, and only
//! Working On may be divided by agent"). The view is the agent's status panel (D284, "The session
//! view is the agent's status panel: Active Tasks, On Hold, and under Waiting On You what its agents
//! actually wait on the person for"). The ready tasks and the unread notifications are not in it.
//! Last stand the memories attached to any principal of the session, once for the whole session
//! (`memory`). Of a retired principal the view shows two things: the tasks it left on hold, so that
//! work an agent parked before its job ended stays in view until someone finishes it, and the
//! memories attached to it, since what an agent learned outlives its job. No visible text of the
//! document holds a record's id: a text's references are named (`text`), and a principal is named by
//! its name.

mod action;
mod freshness;
mod held_records;
mod intention;
mod memory;
mod person;
mod sections;
mod text;

pub use action::{Act, Action, Input};
pub use freshness::Freshness;
pub use held_records::HeldRecords;
pub(crate) use intention::held_by_own_thread;
pub use person::{Person, Reader};
pub use sections::{
    status_words, About, AgentWork, Byline, List, ListKind, Prominence, Row, RowAge, RowAgent, RowKind, Tag, Tone,
    Waiting, TOUCHED, WAITING_THRESHOLD,
};
pub use text::one_line;

use crate::active_hours;
use crate::live_read::LiveRead;
use crate::project_graph::{ProjectGraph, ProjectGraphError, ProjectRecord};
use crate::route::{page_path, Route};
use crate::session_key;
use crate::subject::{NamedSession, Session, SessionFound, SessionName, SessionSubjects};
use crate::working_set::{Holding, Known, Record};
use ankurah::property::PropertyAccessError;
use ankurah::EntityId;
use anyhow::Result;
use intention::IntentionRow;
use memory::AttachedMemory;
use serde::Serialize;
use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap};
use text::{plain, Cited, LINE_LIMIT};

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

/// How a principal comes to be bound to a session that has none, said to whoever reads of the session
/// and may be none of its agents: here to the person, and by `fwd context --session`, in the same words.
pub const COMES_TO_BE_BOUND: &str = "Its agent names itself with `fwd principal add <name> --role <role>`, or a principal that exists already is bound to it (`fwd principal bind`).";

/// What the view says of a session no principal was ever bound to, with how one comes to be.
fn never_bound() -> String {
    format!("No fwd principal is bound to this session yet. {COMES_TO_BE_BOUND}")
}

/// What the view says of a session whose principals have all retired. It has had agents, so
/// nothing tells it how one names itself.
const ALL_RETIRED: &str = "Every fwd principal bound to this session has retired.";

/// What is said of a key alone, `name`, that is the key of each of `sessions`: their full ids. It is said here
/// to the person, and by `fwd session fading` to whoever names a session so, in the same words.
pub fn several_have(name: &SessionName, sessions: &[Session]) -> String {
    let each: Vec<String> = sessions.iter().map(Session::to_string).collect();
    format!("Several sessions have the key {name}: {}.", each.join(", "))
}

/// The view of one session at one moment. It holds no reading of the present and no count of the times it
/// was made, so that two documents are equal when nothing they show changed; an age by the clock is a tag's
/// `at`, and one in the session's active hours grows only as the session opens an hour ([`Row::age`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Document {
    pub title: String,
    /// The page's address, which each row's `path` follows; none while the daemon is out of reach.
    pub page: Option<String>,
    /// The address of this session's companion view: after `page`, the project the page opens on,
    /// where an active principal is bound to the session, and the page's route for the session
    /// ([`Held::companion`]); none while the daemon is out of reach.
    pub companion: Option<String>,
    /// What is said of the whole view: that no principal is bound to the session yet, that those
    /// bound to it have all retired, or that the key it was asked for by is several sessions', that
    /// the daemon is out of reach or a read failed, and what keeps the reader from answering.
    pub lines: Vec<String>,
    /// The active intentions, which stand in every document, then the other sections that have rows
    /// or lines, in [`ListKind`]'s order, each kind once.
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
    /// The session the view is of, by the name it was asked for by, with what the view listens to for
    /// the principals bound to it.
    pub session: NamedSession,
    /// What the session's principals hold, and the person the view is for.
    pub records: HeldRecords,
    /// Every project of the node.
    pub projects: Vec<ProjectRecord>,
    /// The name of every principal of every project, by id, which names the other party of a
    /// question.
    names: HashMap<EntityId, String>,
    cited: Cited,
    /// The session's active intentions as rows, made as they are read, since no address enters
    /// them; then how many assigned intentions could not be read.
    intentions: Vec<IntentionRow>,
    unreadable_intentions: usize,
    /// The intentions assigned to the principals of the session's own thread, read or not, whose
    /// changes the view listens to, each by the id of its record (`HeldIntention::record`).
    assigned: Vec<EntityId>,
    /// The records joined to those intentions, their quotations, which say whose words each holds,
    /// whose changes the view listens to (`intentions::joined_to`).
    quoted: Vec<EntityId>,
    /// The memories attached to the session's principals, in the order the view shows them, then
    /// how many could not be read.
    memories: Vec<AttachedMemory>,
    unreadable_memories: usize,
    /// The session's active hours from that of the oldest last use of anything the view shows on, by which
    /// each row is aged, and what the view listens to for the next; none, and nothing read, where it shows
    /// nothing whose last use is known.
    hours: BTreeSet<i64>,
    hours_followed: Option<LiveRead>,
}

/// Reads what the view of the session `named` names is drawn from, for the person `reader` names,
/// through `graph`, any project's graph of the node: `named` is the session's key or the id of any
/// of its conversations, either with the session's issuer in front or alone ([`SessionName`]). The
/// view is the same whichever it is given, but for a name with an issuer under whose own id somebody
/// is bound while nobody is under the key the records lead it to: that one is taken as given, as an
/// id alone never is ([`SessionName::find`]). A key alone that is several sessions' names none
/// of them, and the view then holds nothing of any and says each one's full id. The projects and
/// their principals are read once.
pub async fn read(graph: &ProjectGraph, named: &str, reader: Reader<'_>) -> Result<Held> {
    let named = SessionName::parse(named)?;
    let known = Known::read(graph).await?;
    let session = named.find(graph, &known).await?;
    // Named by a conversation, the view listens to that conversation's records, whether or not one
    // names its session yet. They are what `session_key::named` reads to say which session the
    // view shows, and a second record that gives the conversation to another session, as two
    // first commands at once can leave one, turns a fresh read into a refusal
    // (`session_key::SessionsDisagree`). Such a record changes no principal and nothing else the
    // view listens to, so the conversation's records alone wake a followed view to the refusal.
    // Named by the key of a session some conversation is recorded for, the view shows the session
    // of that key, and listens to no conversation's records; a key that none is recorded for is
    // taken for a conversation's id (`session_key::named`).
    let named_by_key = session.key.origin == session_key::Origin::App && session.key.id == named.id();
    let conversation_records = match named_by_key {
        true => None,
        false => Some(LiveRead::session_of_conversation(graph, named.id()).await?),
    };
    let records = HeldRecords::read(graph, &known, session.found.one(), reader).await?;
    let here = joined_project(graph, &known)?;
    let (memories, unreadable_memories) = memory::attached_to_session(graph, here, &known, session.found.one()).await?;
    let holders = || records.holdings.iter().chain(&records.left_on_hold);
    let every_record = || holders().flat_map(|h| h.sections.iter().flat_map(|s| &s.records));
    let texts = every_record().flat_map(|r| [Some(r.title.as_str()), r.text.as_deref(), r.hold_reason()]).flatten();
    let texts = texts.chain(memories.iter().flat_map(AttachedMemory::texts));
    let cited = Cited::read(graph, here.uuid, texts, every_record().filter_map(|r| r.about)).await?;
    let names =
        known.projects.iter().flat_map(|(_, all)| all).filter_map(|p| Some((p.id(), p.handle().ok()?))).collect();
    let projects = known.projects.into_iter().map(|(project, _)| project).collect();
    let (mut intentions, mut unreadable_intentions) = (Vec::new(), 0);
    let (mut assigned, mut quoted) = (Vec::new(), Vec::new());
    for held in intention::held_by_own_thread(graph, &records.holdings).await? {
        assigned.push(held.record());
        match held.row(&records.person, &names, &mut quoted).await {
            Some(row) => intentions.push(row),
            // Said by count in the section, as a list says what of it could not be read.
            None => unreadable_intentions += 1,
        }
    }
    let mut held = Held {
        conversation_records,
        session,
        records,
        projects,
        names,
        cited,
        intentions,
        unreadable_intentions,
        assigned,
        quoted,
        memories,
        unreadable_memories,
        hours: BTreeSet::new(),
        hours_followed: None,
    };
    if let (Some(session), Some(oldest)) = (held.session.found.one(), held.oldest_last_use()) {
        let (hours, followed) = active_hours::of_session_followed(graph, session, oldest).await?;
        (held.hours, held.hours_followed) = (hours, Some(followed));
    }
    Ok(held)
}

/// How many questions of the session `named` names wait on the person `reader` names, and how many
/// of its tasks nobody works on, without the view being made: the counts its sections give, each
/// against the threshold. It takes what [`read`] takes, finds the session as that does, so that the
/// view and the counts are of one session, and fails as it does where the session's key or what its
/// principals hold cannot be read, or where the node holds no record of the project of `graph`
/// ([`JoinedProjectNotHeld`]); the cited records, the memories and the intentions, which bear on
/// neither count, are not read. Where the view says in its lines that it could not count
/// everything, the counts say so too ([`Waiting::whole`]).
pub async fn waiting(graph: &ProjectGraph, named: &str, reader: Reader<'_>) -> Result<Waiting> {
    let named = SessionName::parse(named)?;
    let known = Known::read(graph).await?;
    let session = named.find(graph, &known).await?;
    let records = HeldRecords::read(graph, &known, session.found.one(), reader).await?;
    joined_project(graph, &known)?;
    Ok(records.waiting(&session.found))
}

/// The node holds no record of the project whose graph a view, or its counts, are read through. A
/// session's principals are found project by project among those the node holds, so what the
/// principals of this project hold would be missing from either without a word.
#[derive(Debug, thiserror::Error)]
#[error("the node holds no record of the project the view joined through")]
pub struct JoinedProjectNotHeld;

/// The project of `graph`, among those `known` holds.
fn joined_project<'a>(graph: &ProjectGraph, known: &'a Known) -> Result<&'a ProjectRecord, JoinedProjectNotHeld> {
    let mut projects = known.projects.iter().map(|(project, _)| project);
    projects.find(|project| project.record == graph.record()).ok_or(JoinedProjectNotHeld)
}

impl Held {
    /// When the session last used what it has not used for the longest of all the view shows, in milliseconds
    /// since the epoch: the hours are read from that one on, since from a later one on an hour that ages a
    /// row may be missing (`fading::age`).
    fn oldest_last_use(&self) -> Option<i64> {
        let of_intentions = self.intentions.iter().filter_map(|i| i.touched);
        let of_memories = self.memories.iter().filter_map(|m| m.touched);
        self.records.last_uses().into_iter().chain(of_intentions).chain(of_memories).min()
    }

    /// The live queries whose changes can change the view: the projects, the records of the
    /// conversation the view was asked for by, where it was asked for by one, which say the session
    /// it belongs to ([`Held::conversation_records`]), each project's principals bound to the
    /// session or that may change which it is ([`NamedSession::listened`]), each principal's
    /// working set, with the comments on its tasks on hold, the tasks of the session's retired
    /// principals, read at once, with the comments on those they left on hold, the memories
    /// attached to any of the session's principals, active or retired, read at once, the threads of
    /// the questions its agents asked or are asked, read at once, the session's active hours, where a
    /// row is aged by them, the task each question is about, the intentions assigned to the principals
    /// of the session's own thread, each of those intentions with the relations that join its
    /// quotations to it, and each record they join.
    pub fn live_reads(&self) -> BTreeSet<LiveRead> {
        let mut reads = BTreeSet::from([LiveRead::Projects]);
        reads.extend(self.conversation_records.clone());
        for project in &self.projects {
            let bound = |subjects: &SessionSubjects| LiveRead::SessionPrincipals {
                project: project.clone(),
                subjects: subjects.clone(),
            };
            reads.extend(self.session.listened.iter().map(bound));
        }
        for h in &self.records.holdings {
            reads.extend(h.live_reads());
            if h.is_own_thread() {
                reads.insert(LiveRead::IntentionsAssignedTo(h.principal));
            }
            let about = h.sections.iter().flat_map(|s| &s.records).filter_map(|r| r.about);
            reads.extend(about.filter_map(|task| self.cited.about_record(task)).map(LiveRead::AboutTask));
        }
        let questions = self.records.questions();
        if !questions.is_empty() {
            reads.insert(LiveRead::AnswersToAny(questions));
        }
        // Those with no task on hold too: a hold put on a task of one of them brings it into view.
        if !self.records.retired.is_empty() {
            reads.insert(LiveRead::TasksAssignedToAny(self.records.retired.clone()));
        }
        reads.extend(self.hours_followed.clone());
        let principals = self.records.principals();
        if !principals.is_empty() {
            reads.insert(LiveRead::MemoriesAttachedToAny(principals));
        }
        reads.extend(self.records.left_on_hold.iter().flat_map(Holding::live_hold_reasons));
        reads.extend(
            self.assigned.iter().flat_map(|id| [LiveRead::AssignedIntention(*id), LiveRead::QuotationsOf(*id)]),
        );
        reads.extend(self.quoted.iter().map(|id| LiveRead::Quotation(*id)));
        reads
    }

    /// Whether a principal of the session is active, and so an agent of it is there to act on what
    /// the view says: none is where none was ever bound to the session, or where all have retired.
    fn has_active_principal(&self) -> bool {
        !self.records.holdings.is_empty()
    }

    /// The document, its rows' paths following `page`, the page's address: the session's active
    /// intentions, then what its principals hold ([`Held::sections`]), then the memories attached
    /// to it ([`Held::attached_memories`]), all of it, however much that is; the pane's is cut to a
    /// size ([`Held::document_for_pane`]). With no active principal, its first line says which the
    /// session is: no one session, the key it was asked for by being several sessions', each of
    /// which is named by its full id; one no principal was ever bound to, which is told how one
    /// comes to be; or one whose principals have all retired, which has had agents and is told
    /// nothing of naming one.
    pub fn document(&self, page: &str) -> Document {
        let mut lines = self.records.person.lines();
        let which = match &self.session.found {
            SessionFound::Several(sessions) => Some(format!(
                "{} This view shows none of them; each has its own under its full id.",
                several_have(&self.session.name, sessions)
            )),
            _ if self.has_active_principal() => None,
            _ if self.records.retired.is_empty() => Some(never_bound()),
            _ => Some(ALL_RETIRED.into()),
        };
        if let Some(which) = which {
            lines.insert(0, which);
        }
        let listed = self.records.listed();
        let companion = Some(self.companion(page, &self.records.listed_of_active(&listed)));
        let mut sections = vec![self.active_intentions()];
        sections.extend(self.sections(listed, page));
        sections.extend(self.attached_memories(page));
        Document { title: TITLE.into(), page: Some(page.into()), companion, lines, sections }
    }

    /// The address of the session's companion view after `page`, the page's address, on the project
    /// [`Held::project_opened_on`] gives for `held`; it names none where that gives none.
    fn companion(&self, page: &str, held: &[&Record]) -> String {
        let route = Route::session(self.session.name.to_string());
        let path = match self.project_opened_on(held) {
            Some(project) => page_path(project.uuid, &route),
            None => route.hash(),
        };
        format!("{page}{path}")
    }

    /// The project the session's page opens on. The page opens a question or a task with everything that
    /// can be done to it only in the project it runs on, so this is the one with the most of `held`, those
    /// the session's active principals hold ([`HeldRecords::listed_of_active`]); a principal that holds
    /// nothing, as a session's own thread may in a project it has left off, does not draw the page there.
    /// What else the page lists opens alike in any project, so it decides only where they hold no question
    /// or task: then it is the project with the most of the session's intentions, which active principals of
    /// its own thread hold, and of the memories attached to an active principal. Where there is none of those
    /// either, it is the project of the first active principal, the own thread's first; with none active,
    /// none.
    fn project_opened_on<'a>(&'a self, held: &[&'a Record]) -> Option<&'a ProjectRecord> {
        let of_active = |m: &&AttachedMemory| m.to.iter().any(|p| self.records.is_active(p.id));
        let memories = self.memories.iter().filter(of_active).map(|m| &m.project);
        let others = self.intentions.iter().map(|i| &i.project).chain(memories);
        self.project_of_most(held.iter().map(|r| &r.project))
            .or_else(|| self.project_of_most(others))
            .or_else(|| self.records.holdings.first().map(|first| &first.project))
    }

    /// The project that `of_rows`, the project of each of some rows, names the most; of several named as
    /// often, one the session's own thread has a principal in before one it has none in, then the first by
    /// name. None where there are no rows.
    fn project_of_most<'a>(&self, of_rows: impl Iterator<Item = &'a ProjectRecord>) -> Option<&'a ProjectRecord> {
        let mut rows: HashMap<EntityId, (usize, &ProjectRecord)> = HashMap::new();
        for project in of_rows {
            rows.entry(project.record).or_insert((0, project)).0 += 1;
        }
        let has_own_thread = |project: &ProjectRecord| {
            self.records.holdings.iter().any(|h| h.is_own_thread() && h.project.record == project.record)
        };
        let most = rows
            .into_values()
            .min_by_key(|&(count, project)| (Reverse(count), !has_own_thread(project), &project.name, project.uuid));
        most.map(|(_, project)| project)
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
        let aged = |i: &IntentionRow| Row { age: self.age(i.touched), ..i.row.clone() };
        ListKind::ActiveIntentions.list(lines, self.intentions.iter().map(aged).collect())
    }
}

impl Document {
    /// The section `kind`, where the document has it.
    pub fn section(&self, kind: ListKind) -> Option<&List> {
        self.sections.iter().find(|s| s.section == kind)
    }

    /// The document while the daemon is out of reach: what was last shown, saying so, and no page
    /// to open.
    pub fn out_of_reach(&self) -> Document {
        Document {
            title: TITLE.into(),
            page: None,
            companion: None,
            lines: vec![OUT_OF_REACH.into()],
            sections: self.sections.clone(),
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
        }
    }

    /// The document before anything was read: the daemon out of reach, and nothing to show but the
    /// section of the session's active intentions, which stands in every document, saying fwd
    /// cannot read them yet.
    pub fn never_read() -> Document {
        let intentions = ListKind::ActiveIntentions.list(vec![INTENTIONS_NOT_READ.into()], Vec::new());
        Document { title: TITLE.into(), page: None, companion: None, lines: Vec::new(), sections: vec![intentions] }
            .out_of_reach()
    }
}

#[cfg(test)]
mod tests;
