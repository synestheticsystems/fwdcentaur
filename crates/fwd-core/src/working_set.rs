//! What an agent holds, read in one go so that an agent whose context was reset (a new session, a
//! compaction) gets back what it was working on without a command for each part (`fwd context`),
//! and so that the person sees what a session holds (`session_view`). For each principal bound to
//! the agent, in every project of the node, it holds the questions that wait on the principal, the
//! questions the principal asked that wait on someone else, the tasks assigned to it that are not
//! finished, its unread notifications, and, where the reader works, the ready tasks it could start:
//! each a [`Section`], most important first, each a list of records with what a reader names and
//! shows them by. A task moved to another project keeps its assignee, and its messages their
//! authors and addressees (`task_move`), so what names the principal is read wherever it now is,
//! with its project. A retired principal acts for no agent, so it holds nothing an agent takes up;
//! for the person, the read of a session keeps the tasks such a principal left on hold
//! ([`SessionHoldings`]).

use crate::live_read::LiveRead;
use crate::messages::{self, MessageParts};
use crate::model::*;
use crate::ops::{self, MessageContext, ASKS_KEY, ASKS_PROJECT};
use crate::project_graph::{InProjectView, ProjectGraph, ProjectGraphError, ProjectRecord};
use crate::query::with_strings;
use crate::route::Route;
use crate::subject::{self, Agent, Session};
use crate::{hold, reason, routing};
use ankurah::ankql::ast::{Parsed, Selection};
use ankurah::EntityId;
use ankurah_commons::records::EditedView;
use anyhow::{anyhow, Result};
use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap, HashSet};

pub mod active;

/// Whose working set is read.
#[derive(Debug, Clone, Copy)]
pub enum Holder<'a> {
    /// Every principal bound to the agent this subject names (`subject`), in every project of the
    /// node, as a command the agent runs acts as each of them in its project.
    Agent(&'a str),
    /// One principal of the graph's project, for a command that names a principal rather than an
    /// agent (`--as`, or the person).
    Principal(EntityId),
}

/// How much of a working set one read takes: which sections, and how many of the records of those
/// that grow without bound.
#[derive(Debug, Clone)]
pub struct Extent {
    /// The sections read, of [`SectionKind::ALL`].
    pub sections: Vec<SectionKind>,
    /// The project, by its record, whose ready tasks are read: a task is started where one works,
    /// so the frontier is read for the project the reader works in alone, and none is read without
    /// one.
    pub ready_in: Option<EntityId>,
    /// How many ready tasks, and how many unread notifications, are read: their lists grow without
    /// bound, and each notification costs a sentence built from several reads. The other sections
    /// hold what a principal took on or was asked, and are read whole.
    pub ready: usize,
    pub unread: usize,
    /// Whether the reasons of the tasks on hold are read, one read of a task's comments for each, for
    /// a reader that gives them; without them a task on hold is listed with none.
    pub hold_reasons: bool,
}

/// What one principal holds.
#[derive(Debug, Clone)]
pub struct Holding {
    /// The principal's project, which a record of another project is named against.
    pub project: ProjectRecord,
    pub principal: EntityId,
    pub handle: String,
    pub kind: PrincipalKind,
    pub role: Option<AgentRole>,
    /// The agent the principal is bound to (`subject`), if any.
    pub subject: Option<String>,
    /// The sections read for it, in [`SectionKind::ALL`]'s order: the ready tasks only in the
    /// project they are read for ([`Extent::ready_in`]).
    pub sections: Vec<Section>,
    /// The tasks assigned to it that are on hold and whose reasons were read ([`Extent::hold_reasons`]),
    /// each listed with its reason, or among the unreadable where a comment of its hold did not read.
    pub hold_reasons_read_of: Vec<EntityId>,
}

impl Holding {
    /// What `p`, a principal of `project`, holds in `sections`, where the tasks
    /// `hold_reasons_read_of` were read with the reasons of their holds.
    fn of(
        project: &ProjectRecord,
        p: &PrincipalView,
        sections: Vec<Section>,
        hold_reasons_read_of: Vec<EntityId>,
    ) -> Result<Holding> {
        Ok(Holding {
            project: project.clone(),
            principal: p.id(),
            handle: p.handle()?,
            kind: p.kind()?,
            role: ops::role_of(p),
            // Only the view tells a session's own thread from its subagents by it.
            subject: p.subject().ok().flatten(),
            sections,
            hold_reasons_read_of,
        })
    }

    /// Whether the principal is bound to its session's own thread, not to a subagent.
    pub fn is_own_thread(&self) -> bool {
        self.subject.as_deref().and_then(Agent::read).is_some_and(|agent| agent.is_own_thread())
    }

    /// Whether the principal is bound to the agent that `other` is bound to, by whichever spelling of
    /// it: one agent may have a principal in each project.
    pub fn is_same_agent(&self, other: &Holding) -> bool {
        let agent = |holding: &Holding| holding.subject.as_deref().and_then(Agent::read);
        agent(self).zip(agent(other)).is_some_and(|(agent, other)| agent.is_same(&other))
    }

    /// What the principal is, as a sentence or a tag beside its name says it: its role, `agent` for
    /// one that has none, and `person` for a person, who has none.
    pub fn role_word(&self) -> String {
        match (self.kind, self.role) {
            (PrincipalKind::Human, _) => "person".to_string(),
            (PrincipalKind::Agent, Some(role)) => role.to_string(),
            (PrincipalKind::Agent, None) => "agent".to_string(),
        }
    }

    /// The questions asked of the principal, each with whom it is from.
    pub fn asked_of(&self) -> impl Iterator<Item = (&Record, &Party)> {
        self.records(SectionKind::AskedOfYou).filter_map(|r| match &r.kind {
            RecordKind::Ask(Asking::Of { from }) => Some((r, from)),
            _ => None,
        })
    }

    /// The questions the principal asked, each with whom it asks.
    pub fn asked_by(&self) -> impl Iterator<Item = (&Record, &Addressee)> {
        self.records(SectionKind::YouAsked).filter_map(|r| match &r.kind {
            RecordKind::Ask(Asking::By { to }) => Some((r, to)),
            _ => None,
        })
    }

    /// The tasks assigned to the principal, each with its status.
    pub fn assigned(&self) -> impl Iterator<Item = (&Record, TaskStatus)> {
        self.records(SectionKind::Assigned).filter_map(|r| match r.kind {
            RecordKind::Task { status: Some(status), .. } => Some((r, status)),
            _ => None,
        })
    }

    /// The records of the section `kind`, none when it was not read.
    fn records(&self, kind: SectionKind) -> impl Iterator<Item = &Record> {
        self.sections.iter().filter(move |s| s.kind == kind).flat_map(|s| &s.records)
    }

    /// The live queries whose changes can change the questions and the assigned tasks this
    /// holding's sections hold, the reasons of those on hold among them: the live form of each read
    /// they came from, given the principal's id, or in its project its name. The ready tasks have
    /// none, since the frontier is read across the project's whole graph, nor have the unread
    /// notifications, which the one reader that follows a holding, the person's view of a session
    /// (`session_view`), does not show.
    pub fn live_reads(&self) -> Vec<LiveRead> {
        let has = |kind| self.sections.iter().any(|s| s.kind == kind);
        let mut reads = Vec::new();
        if has(SectionKind::AskedOfYou) || has(SectionKind::YouAsked) {
            reads.push(LiveRead::QuestionsTo(self.principal));
            reads.push(LiveRead::QuestionsBy(self.principal));
            reads.push(LiveRead::QuestionsByName {
                project: self.project.clone(),
                handle: self.handle.clone(),
                of_no_one: self.role == Some(AgentRole::Triage),
            });
        }
        if has(SectionKind::Assigned) {
            reads.push(LiveRead::TasksAssignedTo(self.principal));
        }
        reads.extend(self.live_hold_reasons());
        reads
    }

    /// The live queries whose changes can change the reasons of the tasks it has on hold: the comments
    /// on each, since a reason arrives and is edited with no change to its task.
    pub fn live_hold_reasons(&self) -> impl Iterator<Item = LiveRead> + '_ {
        self.hold_reasons_read_of.iter().map(|task| LiveRead::CommentsOnTask(*task))
    }
}

/// A kind of record a working set lists, by how much it matters to an agent coming back to its
/// work, most first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, strum::Display)]
#[strum(serialize_all = "snake_case")]
pub enum SectionKind {
    /// Open questions asked of the principal: by its id, wherever the question is, or by its name or
    /// of no one in particular in its project, as routing reads whom a question asks.
    AskedOfYou,
    /// Open questions the principal asked of someone, or of no one in particular, wherever they are.
    YouAsked,
    /// Tasks assigned to the principal that are not done, cancelled or rejected, wherever they are.
    Assigned,
    Unread,
    /// The frontier as the principal sees it (`ops::ready_tasks`), less the tasks assigned to it,
    /// which [`SectionKind::Assigned`] lists when it is read.
    Ready,
}

impl SectionKind {
    pub const ALL: [SectionKind; 5] = [
        SectionKind::AskedOfYou,
        SectionKind::YouAsked,
        SectionKind::Assigned,
        SectionKind::Unread,
        SectionKind::Ready,
    ];
}

/// The records of one section.
#[derive(Debug, Clone)]
pub struct Section {
    pub kind: SectionKind,
    /// The records read, in order: all of them but those a limit leaves unread.
    pub records: Vec<Record>,
    /// How many records the section holds.
    pub total: usize,
    /// How many records a whole list of the section's kind holds besides `total`, which another
    /// section lists instead: the ready tasks assigned to the principal, listed as assigned.
    pub listed_elsewhere: usize,
    /// The records of the section that could not be read, by id: listed nowhere and not in
    /// `total`, so that a reader is told what is missing rather than shown less without a word.
    pub unreadable: Vec<EntityId>,
}

/// A record as a working set lists it: what it is, where it is, what a reader names it by and its
/// own text, each reader composing its own line from them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub id: EntityId,
    pub kind: RecordKind,
    /// Its own name, its whitespace collapsed so that it is one line whatever its text holds: a
    /// task's title, a question's first words (`reason::NAME_WORDS`), a notification's inbox
    /// sentence.
    pub title: String,
    /// Its own text, whole: a task's what, a question's text; none for a notification, whose
    /// sentence is its title, and none where it could not be read.
    pub text: Option<String>,
    /// When it was made, in milliseconds since the epoch; none where it could not be read, where
    /// nothing orders by it.
    pub created: Option<i64>,
    /// When it last changed, in milliseconds since the epoch: for a task assigned to the principal,
    /// its last change, which is no earlier than the moment the task came to the principal, since
    /// its assignment is a change of the task; for a question, the last edit of its text, none for
    /// one that stands as it was asked. None for any other record.
    pub changed: Option<i64>,
    /// Who made the last edit of a question's text, where the edit names them, as one made before
    /// 2026-09-30 does not (`messages::LastEdit`); none for any other record.
    pub edited_by: Option<EntityId>,
    /// The task it is about, for a question asked about one; none for any other record.
    pub about: Option<EntityId>,
    /// How soon a question wants its answer; none for any other record.
    pub priority: Option<MessagePriority>,
    /// The project the record is in, which a moved record has as another than its principal's.
    pub project: ProjectRecord,
    /// Where the page shows it; none where the page has no route of its own for it.
    pub route: Option<Route>,
}

impl Record {
    /// The reason of its hold, for a task on hold whose reason was read and that has one.
    pub fn hold_reason(&self) -> Option<&str> {
        match &self.kind {
            RecordKind::Task { hold_reason, .. } => hold_reason.as_deref(),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, strum::Display)]
#[strum(serialize_all = "snake_case")]
pub enum RecordKind {
    Ask(Asking),
    /// A task, with its status, an assigned task's always and a ready task's where it could be read,
    /// and, for a task on hold alone, the reason of its hold (`hold::reason_of`), where the read takes
    /// the reasons of holds and it has one.
    Task {
        status: Option<TaskStatus>,
        hold_reason: Option<String>,
    },
    Notification,
}

/// The other party to a question, as the list it stands in names it: who asked a question asked
/// of the principal, whom a question the principal asked asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asking {
    Of { from: Party },
    By { to: Addressee },
}

/// A principal by its id, and its name as a reader in the principal's project is shown it
/// (`ops::handle_of`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Party {
    pub id: EntityId,
    pub handle: String,
}

/// Whom a question asks, as its context says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Addressee {
    Principal(Party),
    /// A name that is no principal's id, as the question was written: a principal's name, with or
    /// without the at-sign, which routing reads in the question's project.
    Name(String),
    /// No one in particular, which the triage agent of the scope it concerns answers.
    NoOne,
}

/// The working set of `holder`, read through `graph`, as `extent` says: one [`Holding`] per
/// principal, an agent's as [`read_agent`] gives them.
pub async fn read(graph: &ProjectGraph, holder: Holder<'_>, extent: &Extent) -> Result<Vec<Holding>> {
    match holder {
        Holder::Agent(agent) => read_agent(graph, &Known::read(graph).await?, agent, extent).await,
        Holder::Principal(id) => {
            let projects = graph.projects().await?;
            let mut read = Read { projects: &projects, extent, handles: HashMap::new() };
            let project = projects
                .iter()
                .find(|p| p.record == graph.record())
                .ok_or_else(|| anyhow!("the node holds no record of this graph's project"))?;
            let p: PrincipalView = graph.get(id).await?;
            Ok(vec![read.holding(graph, project, &p, &ops::principals(graph).await?).await?])
        }
    }
}

/// The working set of the agent whose subject is `agent`, in the projects `known` holds, for a reader that
/// needs those for more: one [`Holding`] per principal at work bound to it, that of the graph's own project
/// first and the others by name, then by id, since two may share a name; none where none is.
pub async fn read_agent(graph: &ProjectGraph, known: &Known, agent: &str, extent: &Extent) -> Result<Vec<Holding>> {
    let projects: Vec<ProjectRecord> = known.projects.iter().map(|(project, _)| project.clone()).collect();
    let mut read = Read { projects: &projects, extent, handles: HashMap::new() };
    let mut own_first: Vec<_> = known.projects.iter().collect();
    own_first.sort_by_key(|(project, _)| project.record != graph.record());
    let mut held = Vec::new();
    for (project, principals) in own_first {
        // A retired principal acts for no agent, so what it holds is no agent's to take up.
        match subject::principal_among(principals, agent)? {
            Some(p) if p.active()? => {
                held.push(read.holding(&graph.graph_of_project(project), project, &p, principals).await?)
            }
            _ => {}
        }
    }
    Ok(held)
}

/// Every project of the node, by name, then by id, and each one's principals, read once for a
/// reader that needs them for more than one working set.
#[derive(Debug, Clone)]
pub struct Known {
    pub projects: Vec<(ProjectRecord, Vec<PrincipalView>)>,
}

impl Known {
    pub async fn read(graph: &ProjectGraph) -> Result<Known> {
        let mut projects = graph.projects().await?;
        projects.sort_by_key(|p| (p.name.clone(), p.uuid));
        let mut known = Vec::with_capacity(projects.len());
        for project in projects {
            let principals = ops::principals(&graph.graph_of_project(&project)).await?;
            known.push((project, principals));
        }
        Ok(Known { projects: known })
    }

    /// The subject of every principal of every project that has one, retired ones included, less any
    /// that cannot be read: what a session's name is looked for among (`subject::SessionName::find`).
    pub(crate) fn subjects(&self) -> impl Iterator<Item = String> + '_ {
        self.projects.iter().flat_map(|(_, principals)| principals).filter_map(|p| p.subject().ok().flatten())
    }
}

/// What the principals bound to the agents of a session hold, as the person's view of the session
/// shows it (`session_view`): each list those of the session's own thread first, then its
/// subagents', each in the order of the projects read, then by name, then by id.
#[derive(Debug, Clone, Default)]
pub struct SessionHoldings {
    /// The working set of each active principal.
    pub active: Vec<Holding>,
    /// Of each retired principal that left any, the tasks it left on hold, as a holding of those
    /// tasks alone. A retired principal acts for no agent, so nothing else it holds comes back; a
    /// task it parked still waits for someone to finish it, as built work waits for its merge once
    /// its agent's job has ended, and the person's view of the session is where that shows (D284,
    /// "The session view is the agent's status panel: Active Tasks, On Hold, and under Waiting On
    /// You what its agents actually wait on the person for").
    pub left_on_hold: Vec<Holding>,
    /// Every retired principal bound to an agent of the session, with or without a task on hold:
    /// a hold put on a task of any of them, or one that ends, changes what they left on hold.
    pub retired: BTreeSet<EntityId>,
}

/// What the principals bound to an agent of `session` hold, in the projects `known` holds
/// ([`SessionHoldings`]). The tasks of its retired principals are read at once, since a session
/// gains one with every agent whose job ends.
pub async fn read_session(
    graph: &ProjectGraph,
    known: &Known,
    session: &Session,
    extent: &Extent,
) -> Result<SessionHoldings> {
    let projects: Vec<ProjectRecord> = known.projects.iter().map(|(project, _)| project.clone()).collect();
    let mut read = Read { projects: &projects, extent, handles: HashMap::new() };
    let mut retired = BTreeSet::new();
    for (_, principals) in &known.projects {
        for p in session.principals(principals) {
            if !p.active()? {
                retired.insert(p.id());
            }
        }
    }
    let mut left = read.left_on_hold(graph, &retired).await?;
    let (mut active, mut left_on_hold) = (Vec::new(), Vec::new());
    for (project, principals) in &known.projects {
        let there = graph.graph_of_project(project);
        for p in subject::by_name(session.principals(principals)) {
            if !retired.contains(&p.id()) {
                active.push(read.holding(&there, project, p, principals).await?);
            } else if let Some(mut tasks) = left.remove(&p.id()) {
                let hold_reasons_read_of = std::mem::take(&mut tasks.hold_reasons_read_of);
                left_on_hold.push(Holding::of(
                    project,
                    p,
                    vec![whole(SectionKind::Assigned, tasks)],
                    hold_reasons_read_of,
                )?);
            }
        }
    }
    // A stable sort, so that those of each thread keep the order they were read in.
    for holdings in [&mut active, &mut left_on_hold] {
        holdings.sort_by_key(|h| !h.is_own_thread());
    }
    Ok(SessionHoldings { active, left_on_hold, retired })
}

/// One read of a working set: what it reads, and what it has read once and names records by.
struct Read<'a> {
    projects: &'a [ProjectRecord],
    extent: &'a Extent,
    /// Each principal's handle as a reader in a project is shown it, by that project's record and
    /// the principal's id.
    handles: HashMap<(EntityId, EntityId), String>,
}

/// Records read for a section, and those that could not be read.
#[derive(Default)]
struct Listed {
    records: Vec<Record>,
    unreadable: Vec<EntityId>,
    /// Of tasks, those on hold whose reasons were read, among the records or the unreadable.
    hold_reasons_read_of: Vec<EntityId>,
}

/// The reason of each task on hold whose reason was read, or why a comment on it did not read.
type HoldReasons = HashMap<EntityId, Result<Option<String>, ProjectGraphError>>;

impl Read<'_> {
    async fn holding(
        &mut self,
        graph: &ProjectGraph,
        project: &ProjectRecord,
        p: &PrincipalView,
        principals: &[PrincipalView],
    ) -> Result<Holding> {
        let me = p.id();
        let wanted = self.extent.sections.clone();
        let (mut asked_of_you, mut you_asked) =
            if wanted.contains(&SectionKind::AskedOfYou) || wanted.contains(&SectionKind::YouAsked) {
                self.questions(graph, p, principals).await?
            } else {
                Default::default()
            };
        let mut assigned =
            if wanted.contains(&SectionKind::Assigned) { self.assigned(graph, me).await? } else { Listed::default() };
        let hold_reasons_read_of = std::mem::take(&mut assigned.hold_reasons_read_of);
        let listed_as_assigned: HashSet<EntityId> = assigned.records.iter().map(|r| r.id).collect();
        let mut sections = Vec::new();
        for kind in SectionKind::ALL.into_iter().filter(|kind| wanted.contains(kind)) {
            sections.push(match kind {
                SectionKind::AskedOfYou => whole(kind, std::mem::take(&mut asked_of_you)),
                SectionKind::YouAsked => whole(kind, std::mem::take(&mut you_asked)),
                SectionKind::Assigned => whole(kind, std::mem::take(&mut assigned)),
                SectionKind::Unread => self.unread(graph, project, me).await?,
                SectionKind::Ready if self.extent.ready_in == Some(project.record) => {
                    self.ready(graph, project, me, &listed_as_assigned).await?
                }
                SectionKind::Ready => continue,
            });
        }
        Holding::of(project, p, sections, hold_reasons_read_of)
    }

    /// The open questions asked of `p` and those it asked ([`open_questions`]), each list by the
    /// priority it wants its answer at, then newest first, as the Questions page lists them, then by id.
    async fn questions(
        &mut self,
        graph: &ProjectGraph,
        p: &PrincipalView,
        principals: &[PrincipalView],
    ) -> Result<(Listed, Listed)> {
        let OpenQuestions { asked_of, asked_by, unreadable } = open_questions(graph, p, principals).await?;
        let (mut asked_of_you, mut you_asked) = (Listed { unreadable, ..Default::default() }, Listed::default());
        self.questions_as_records(graph, asked_of, true, &mut asked_of_you).await?;
        self.questions_as_records(graph, asked_by, false, &mut you_asked).await?;
        Ok((asked_of_you, you_asked))
    }

    /// `messages` as records in `listed`, each named by its first words, as a message is named
    /// elsewhere (`reason::NAME_WORDS`), with whom it is from (`asked_of`) or whom it asks; one
    /// whose fields cannot be read among `listed`'s unreadable.
    async fn questions_as_records(
        &mut self,
        graph: &ProjectGraph,
        messages: Vec<(PlacementView, MessageParts)>,
        asked_of: bool,
        listed: &mut Listed,
    ) -> Result<()> {
        let mut keyed = Vec::new();
        for m in messages {
            let edited = graph.component_of::<EditedView>(&m.0).await?;
            match question_facts(&m, edited.as_ref()) {
                Ok(facts) => keyed.push((facts, m.0)),
                Err(_) => listed.unreadable.push(m.0.id()),
            }
        }
        keyed.sort_by_key(|(f, m)| (f.priority, Reverse(f.created), m.id()));
        for (facts, m) in keyed {
            let asking = if asked_of {
                Asking::Of { from: Party { id: facts.author, handle: self.handle(graph, facts.author).await? } }
            } else {
                let to = match facts.to.map(|to| (to.parse::<EntityId>(), to)) {
                    Some((Ok(id), _)) => Addressee::Principal(Party { id, handle: self.handle(graph, id).await? }),
                    Some((Err(_), name)) => Addressee::Name(name),
                    None => Addressee::NoOne,
                };
                Asking::By { to }
            };
            let title = reason::first_words(&facts.content, reason::NAME_WORDS);
            let written = Written {
                changed: facts.edited.map(|(at, _)| at),
                edited_by: facts.edited.and_then(|(_, by)| by),
                about: facts.about,
                priority: Some(facts.priority),
                ..Written::at(&title, Some(facts.content), facts.created)
            };
            listed.records.push(self.record(
                m.id(),
                RecordKind::Ask(asking),
                written,
                m.project_id()?,
                Some(Route::question(m.id())),
            )?);
        }
        Ok(())
    }

    /// The tasks assigned to `me` that are not done, cancelled or rejected, wherever they are, in
    /// the order [`Read::tasks_as_records`] lists a principal's.
    async fn assigned(&mut self, graph: &ProjectGraph, me: EntityId) -> Result<Listed> {
        let tasks = graph.unfinished_tasks_assigned_to(me).await?;
        let reasons = self.hold_reasons(graph, &tasks).await?;
        self.tasks_as_records(tasks, reasons)
    }

    /// The reasons of those of `tasks` that are on hold, where the read takes them
    /// ([`Extent::hold_reasons`]). A read of comments that fails fails the whole; one that finds a
    /// comment that does not read says so of its task alone.
    async fn hold_reasons(&self, graph: &ProjectGraph, tasks: &[(TaskView, TaskParts)]) -> Result<HoldReasons> {
        let mut reasons = HoldReasons::new();
        if !self.extent.hold_reasons {
            return Ok(reasons);
        }
        for (task, _) in tasks {
            // One whose status cannot be read is among the unreadable for that.
            if task.status().ok() != Some(TaskStatus::OnHold) {
                continue;
            }
            match hold::reason_of(graph, task).await {
                Err(failed) if !matches!(failed, ProjectGraphError::Property(_)) => return Err(failed.into()),
                reason => drop(reasons.insert(task.id(), reason)),
            }
        }
        Ok(reasons)
    }

    /// What the principals `retired` left on hold, by principal: of the unfinished tasks assigned
    /// to any of them, wherever they are, those on hold, with the tasks of that principal that
    /// could not be read, which may be on hold too. A principal with neither has no entry.
    async fn left_on_hold(
        &self,
        graph: &ProjectGraph,
        retired: &BTreeSet<EntityId>,
    ) -> Result<HashMap<EntityId, Listed>> {
        let mut by_assignee: HashMap<EntityId, Vec<(TaskView, TaskParts)>> = HashMap::new();
        for (task, parts) in graph.unfinished_tasks_assigned_to_any(retired).await? {
            // Read by its assignee, it has one.
            if let Some(assignee) = ops::assignee_of(&task)? {
                by_assignee.entry(assignee).or_default().push((task, parts));
            }
        }
        let mut left = HashMap::new();
        for (principal, tasks) in by_assignee {
            let reasons = self.hold_reasons(graph, &tasks).await?;
            let mut listed = self.tasks_as_records(tasks, reasons)?;
            listed.records.retain(|r| matches!(r.kind, RecordKind::Task { status: Some(TaskStatus::OnHold), .. }));
            if !listed.records.is_empty() || !listed.unreadable.is_empty() {
                left.insert(principal, listed);
            }
        }
        Ok(left)
    }

    /// `tasks`, the unfinished tasks assigned to one principal, as records: the started ones first,
    /// then those to start, those in review and those proposed, and last those on hold, which no
    /// one works on now, each by priority, a task with none last, then oldest first, then by id;
    /// one whose fields, or whose reason among `reasons`, cannot be read among the unreadable.
    fn tasks_as_records(&self, tasks: Vec<(TaskView, TaskParts)>, mut reasons: HoldReasons) -> Result<Listed> {
        let mut listed = Listed::default();
        let mut keyed = Vec::new();
        for (t, parts) in tasks {
            let reason = reasons.remove(&t.id());
            listed.hold_reasons_read_of.extend(reason.is_some().then(|| t.id()));
            match task_facts(&t, &parts, reason.unwrap_or(Ok(None))) {
                Ok(facts) => keyed.push((facts, t)),
                Err(_) => listed.unreadable.push(t.id()),
            }
        }
        let stage = |status: TaskStatus| match status {
            TaskStatus::InProgress => 0,
            TaskStatus::Open => 1,
            TaskStatus::InReview => 2,
            TaskStatus::Proposed => 3,
            TaskStatus::OnHold => 4,
            // No task of these is read here.
            TaskStatus::Done | TaskStatus::Cancelled | TaskStatus::Rejected => 5,
        };
        keyed.sort_by_key(|(f, t)| (stage(f.status), f.priority.unwrap_or(i64::MAX), f.created, t.id()));
        for (facts, t) in keyed {
            let written =
                Written { changed: Some(facts.changed), ..Written::at(&facts.title, facts.what, facts.created) };
            listed.records.push(self.record(
                t.id(),
                RecordKind::Task { status: Some(facts.status), hold_reason: facts.hold_reason },
                written,
                t.project_id()?,
                Some(Route::task(t.id())),
            )?);
        }
        Ok(listed)
    }

    /// `me`'s unread notifications, in the inbox's order, each by its inbox sentence without the
    /// way to answer it, the first [`Extent::unread`] of them read.
    async fn unread(&mut self, graph: &ProjectGraph, project: &ProjectRecord, me: EntityId) -> Result<Section> {
        let unread = ops::inbox(graph, me, true).await?;
        let mut records = Vec::new();
        for n in unread.iter().take(self.extent.unread) {
            let sentence = reason::plain(&reason::gather(graph, n, None).await?);
            let written = Written {
                title: &sentence,
                text: None,
                created: n.created().ok(),
                changed: None,
                edited_by: None,
                about: None,
                priority: None,
            };
            records.push(self.record(n.id(), RecordKind::Notification, written, project.record, None)?);
        }
        Ok(Section {
            kind: SectionKind::Unread,
            records,
            total: unread.len(),
            listed_elsewhere: 0,
            unreadable: Vec::new(),
        })
    }

    /// The ready tasks `me` could start in `project`, less those `listed` as assigned, the first
    /// [`Extent::ready`] of them read.
    async fn ready(
        &mut self,
        graph: &ProjectGraph,
        project: &ProjectRecord,
        me: EntityId,
        listed: &HashSet<EntityId>,
    ) -> Result<Section> {
        let frontier = ops::ready_tasks(graph, Some(me)).await?;
        let (elsewhere, ready): (Vec<_>, Vec<_>) =
            frontier.into_iter().partition(|(task, _)| listed.contains(&task.id()));
        let mut records = Vec::new();
        let mut unreadable = Vec::new();
        for (t, (title, what, ..)) in ready.iter().take(self.extent.ready) {
            // `fwd context` lists a ready task by its title; what else it is, a reader takes where
            // it reads.
            match title.title() {
                Ok(title) => records.push(self.record(
                    t.id(),
                    RecordKind::Task { status: t.status().ok(), hold_reason: None },
                    Written {
                        title: &title,
                        text: ops::text(what.description()).ok(),
                        created: t.created().ok(),
                        changed: None,
                        edited_by: None,
                        about: None,
                        priority: None,
                    },
                    project.record,
                    Some(Route::task(t.id())),
                )?),
                Err(_) => unreadable.push(t.id()),
            }
        }
        let total = ready.len() - unreadable.len();
        Ok(Section { kind: SectionKind::Ready, records, total, listed_elsewhere: elsewhere.len(), unreadable })
    }

    /// A record of the project whose record is `project`, its title on one line.
    fn record(
        &self,
        id: EntityId,
        kind: RecordKind,
        written: Written<'_>,
        project: EntityId,
        route: Option<Route>,
    ) -> Result<Record> {
        let project = self
            .projects
            .iter()
            .find(|p| p.record == project)
            .ok_or_else(|| anyhow!("{} is a record of a project the node holds no record of", id.to_base64()))?
            .clone();
        let Written { title, text, created, changed, edited_by, about, priority } = written;
        let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
        Ok(Record { id, kind, title, text, created, changed, edited_by, about, priority, project, route })
    }

    /// The handle of `principal` as a reader in `graph`'s project is shown it (`ops::handle_of`),
    /// read once in a read.
    async fn handle(&mut self, graph: &ProjectGraph, principal: EntityId) -> Result<String> {
        let key = (graph.record(), principal);
        if let Some(handle) = self.handles.get(&key) {
            return Ok(handle.clone());
        }
        let handle = ops::handle_of(graph, principal).await?;
        self.handles.insert(key, handle.clone());
        Ok(handle)
    }
}

/// A section of `listed`, read whole.
fn whole(kind: SectionKind, listed: Listed) -> Section {
    Section {
        kind,
        total: listed.records.len(),
        records: listed.records,
        listed_elsewhere: 0,
        unreadable: listed.unreadable,
    }
}

/// The open questions between a principal and others, in no order.
struct OpenQuestions {
    asked_of: Vec<(PlacementView, MessageParts)>,
    asked_by: Vec<(PlacementView, MessageParts)>,
    /// Those that may be asked of it, and do not say of whom they are.
    unreadable: Vec<EntityId>,
}

/// The open questions asked of `p`, a principal of `graph`'s project, whose `principals` are given, and
/// those it asked. Only messages that ask someone are read: those that ask `p` by its id, wherever they
/// are; in its project, those that ask it by its handle, with or without the at-sign routing reads it
/// with, and, for a triage agent, those asked of no one in particular, which routing's rule weighs
/// (`routing::asked_of`), since only a triage agent answers first for them; and those `p` wrote that ask
/// someone, wherever they are. A question asked of it that two of these find is given once.
async fn open_questions(
    graph: &ProjectGraph,
    p: &PrincipalView,
    principals: &[PrincipalView],
) -> Result<OpenQuestions> {
    let me = p.id();
    let mut asked_of = graph.open_questions_to(me).await?;
    let mut candidates: Vec<(PlacementView, MessageParts)> =
        graph.fetch(questions_by_name(&p.handle()?, ops::holds(p, AgentRole::Triage))?).await?;
    candidates.retain(|(m, _)| asked_of.iter().all(|(a, _)| a.id() != m.id()));
    let mut unreadable = Vec::new();
    for m in candidates {
        match MessageContext::from_view(&m) {
            Ok(mc) => {
                if routing::asked_of(graph, principals, &mc).await?.is_some_and(|a| a.recipient() == me) {
                    asked_of.push(m);
                }
            }
            Err(_) => unreadable.push(m.0.id()),
        }
    }
    Ok(OpenQuestions { asked_of, asked_by: graph.open_questions_by(me).await?, unreadable })
}

/// What a question is listed by.
struct QuestionFacts {
    author: EntityId,
    to: Option<String>,
    priority: MessagePriority,
    created: i64,
    /// The last edit of its text, for one edited since it was asked.
    edited: Option<messages::LastEdit>,
    content: String,
    /// The task it was asked about.
    about: Option<EntityId>,
}

/// What the question `question` is listed by, `edited` being what it carries of its last edit.
fn question_facts(question: &(PlacementView, MessageParts), edited: Option<&EditedView>) -> Result<QuestionFacts> {
    let context = MessageContext::from_view(question)?;
    let (_, (message, written, routing)) = question;
    Ok(QuestionFacts {
        author: written.by()?.id()?,
        to: context.to,
        priority: routing.priority()?,
        created: messages::written_at(written)?,
        edited: edited.map(messages::last_edit).transpose()?,
        content: ops::text(message.content())?,
        about: context.task_id,
    })
}

/// What an assigned task is listed by: all of it but its what, which only the view shows.
struct TaskFacts {
    title: String,
    what: Option<String>,
    status: TaskStatus,
    /// The reason of its hold, for a task on hold whose reason was read and that has one.
    hold_reason: Option<String>,
    priority: Option<i64>,
    created: i64,
    /// When it last changed.
    changed: i64,
}

fn task_facts(
    t: &TaskView,
    (title, what, _, _, priority, _): &TaskParts,
    hold_reason: Result<Option<String>, ProjectGraphError>,
) -> Result<TaskFacts> {
    Ok(TaskFacts {
        title: title.title()?,
        what: ops::text(what.description()).ok(),
        status: t.status()?,
        hold_reason: hold_reason?,
        priority: priority.priority()?,
        created: t.created()?,
        changed: t.updated()?,
    })
}

/// What a record says of itself, from which [`Read::record`] makes it.
struct Written<'a> {
    title: &'a str,
    text: Option<String>,
    created: Option<i64>,
    changed: Option<i64>,
    edited_by: Option<EntityId>,
    about: Option<EntityId>,
    priority: Option<MessagePriority>,
}

impl<'a> Written<'a> {
    /// What a record made at `created` says of itself, with no change read, about no task and of no
    /// priority.
    fn at(title: &'a str, text: Option<String>, created: i64) -> Written<'a> {
        Written { title, text, created: Some(created), changed: None, edited_by: None, about: None, priority: None }
    }
}

/// The open questions of a project that ask the principal named `handle` by that name, with or
/// without the at-sign routing reads it with, and, when it answers for them (`of_no_one`, a triage
/// agent's), those asked of no one in particular, which routing's rule then weighs
/// (`routing::asked_of`): what [`open_questions`] reads beside the questions asked by its id, and
/// the live form of it ([`LiveRead::QuestionsByName`]).
pub fn questions_by_name(handle: &str, of_no_one: bool) -> Result<Selection<Parsed>> {
    // The browser's IndexedDB engine fails a whole read, a live query as a fetch, on a row that
    // lacks a JSON path the predicate compares, where SQLite skips the row (Ankurah task g5M3ZVqe,
    // seen in Ankurah 0.10.2), so each comparison of one is guarded by IS NOT NULL, which selects
    // the same rows.
    let mut by_rule = format!(
        "status = '{}' AND ((context.to IS NOT NULL AND (context.to = ? OR context.to = ?))",
        MessageStatus::Active
    );
    if of_no_one {
        by_rule.push_str(&format!(" OR (context.{ASKS_KEY} IS NOT NULL AND context.{ASKS_KEY} = '{ASKS_PROJECT}')"));
    }
    by_rule.push(')');
    with_strings(&by_rule, &[handle, &format!("@{handle}")])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::evaluate;
    use ankurah::Value;
    use uuid::Uuid;

    /// A principal is named by its role; an agent that selected none is an `agent`, never a blank
    /// or a role it did not select; and a person is a `person`.
    #[test]
    fn a_principal_is_what_its_role_says_and_an_agent_with_none_is_an_agent() {
        let word = |kind, role| {
            let holding = Holding {
                project: ProjectRecord {
                    record: EntityId::from_bytes([1; 32]),
                    uuid: Uuid::nil(),
                    name: "alpha".into(),
                },
                principal: EntityId::from_bytes([2; 32]),
                handle: "sam".into(),
                kind,
                role,
                subject: None,
                sections: Vec::new(),
                hold_reasons_read_of: Vec::new(),
            };
            holding.role_word()
        };
        assert_eq!(word(PrincipalKind::Agent, Some(AgentRole::Implementer)), "implementer");
        assert_eq!(word(PrincipalKind::Agent, None), "agent");
        assert_eq!(word(PrincipalKind::Human, None), "person");
    }

    /// The questions asked of a principal by its name skip a message that lacks the paths they
    /// compare, as SQL skips it, where the browser's engine would fail the whole fetch (Ankurah task
    /// g5M3ZVqe); they keep one asked by the name, and for a triage agent one asked of no one in
    /// particular.
    #[test]
    fn the_questions_asked_by_name_skip_a_message_without_the_paths_they_compare() {
        let active = || ("status", Value::String("active".into()));
        let reply = [active()];
        let named = [active(), ("context.to", Value::String("@lead-sam".into()))];
        let of_no_one = [active(), ("context.asks", Value::String("project".into()))];
        for triage in [false, true] {
            let selection = questions_by_name("lead-sam", triage).expect("a selection");
            assert_eq!(evaluate(&selection, &reply), Ok(false), "a triage agent's: {triage}");
            assert_eq!(evaluate(&selection, &named), Ok(true), "a triage agent's: {triage}");
            assert_eq!(evaluate(&selection, &of_no_one), Ok(triage), "a triage agent's: {triage}");
        }
    }
}
