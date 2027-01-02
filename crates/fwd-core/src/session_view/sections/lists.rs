//! What the session's principals hold, as the view's sections after its active intentions. Each
//! section stands once, for the whole session, whatever principals and projects its agents hold,
//! and a record two of them would list is listed once (D309, "On the Current Session page Waiting
//! On You and Working On are top-level sections: questions are listed by priority with a muted
//! lozenge for who asks, and only Working On may be divided by agent"; the section it calls Working
//! On is titled Active Tasks, D284).
//!
//! In this order: what waits on the person, the open questions the session's agents asked them that
//! they have not answered in the question's thread, as the page's Waiting on you counts a question,
//! in the order the person triages them, by priority and then the oldest first; the active tasks,
//! the questions asked of its agents and then the tasks assigned to them that they work on now; the
//! backlog, the tasks assigned to them that are next up; the tasks on hold, those a retired
//! principal left among them; and what waits on others, the open questions they asked of anyone
//! else or of no one in particular. A question asked of no one in particular is asked of the triage
//! agent that answers first for it, as routing reads it, so where that agent is of the session the
//! question is among the active tasks. Which of the three a task stands in is `fwd context`'s rule
//! too (`TaskStatus::listed_as`). But for what waits on the person, the records go principal by
//! principal, in the order the principals were read, the session's own thread's first, each
//! principal's in the read-back's order; among the active tasks every principal's questions so go
//! before any principal's task, and on hold what the retired principals left goes last.
//!
//! The session's own thread is the agent the person talks with, so a section that holds its records
//! alone names no agent. Where a section holds another agent's, the active tasks are divided by
//! agent if several have work there, and every other row says whose it is ([`Row::agent`]).

use super::rows::Asked;
use super::threshold::mark_over;
use super::{AgentWork, List, ListKind, Row, RowAgent, Tag};
use crate::model::TaskStatus;
use crate::ops::and_list;
use crate::project_graph::ProjectRecord;
use crate::rules::ListedAs;
use crate::session_view::text::{plain, LINE_LIMIT, TITLE_LIMIT};
use crate::session_view::{Held, HeldRecords};
use crate::working_set::{Addressee, Holding, Record, SectionKind};
use ankurah::EntityId;
use std::collections::{BTreeMap, BTreeSet};

/// The sections of what the session's principals hold, in the order they stand.
const KINDS: [ListKind; 5] =
    [ListKind::WaitsOnYou, ListKind::ActiveTasks, ListKind::Backlog, ListKind::OnHold, ListKind::WaitsOnOthers];

/// A record of a section, with the principal of the session that holds it.
pub(in crate::session_view) struct HeldRecord<'a> {
    holder: &'a Holding,
    record: &'a Record,
    entry: Entry<'a>,
}

/// A held record as it stands in its section: a question, with its other party, or a task, with its
/// status.
#[derive(Clone, Copy)]
enum Entry<'a> {
    Question(Asked<'a>),
    Task(TaskStatus),
}

impl HeldRecord<'_> {
    /// The agent whose row this record's is, and how it is the agent's.
    fn agent(&self) -> RowAgent {
        let how = match self.entry {
            Entry::Question(Asked::You | Asked::To(_)) => "asked by",
            Entry::Question(Asked::From(_)) => "asked of",
            Entry::Task(_) => "assigned to",
        };
        let name = plain(&self.holder.handle, TITLE_LIMIT);
        RowAgent { whose: format!("{how} {name}"), name }
    }
}

/// The records of a session that could not be read, by id, each once, a question one of the
/// session's agents asked another among those asked of its agents alone.
pub(super) struct UnreadableRecords {
    /// The questions asked of the session's agents.
    pub(super) asked_of_agents: BTreeSet<EntityId>,
    /// The tasks assigned to them, what a retired one may have left on hold among them.
    pub(super) assigned: BTreeSet<EntityId>,
    /// The other questions they asked, of the person or of anyone else.
    pub(super) asked_of_others: BTreeSet<EntityId>,
}

/// What one agent of the session holds of a section: the principals it holds it as, the first of
/// them in the view's order and then the others, and its records, in the section's order.
struct AgentRecords<'a> {
    first: &'a Holding,
    others: Vec<&'a Holding>,
    records: Vec<&'a HeldRecord<'a>>,
}

impl AgentRecords<'_> {
    /// What `word` says of each of its principals, in their order, each word once.
    fn each_once(&self, word: impl Fn(&Holding) -> String) -> Vec<String> {
        let mut said = Vec::new();
        for word in std::iter::once(self.first).chain(self.others.iter().copied()).map(word) {
            if !said.contains(&word) {
                said.push(word);
            }
        }
        said
    }
}

impl Held {
    /// The sections of what the session's principals hold, `listed` ([`HeldRecords::listed`]), one with
    /// neither rows nor lines left out, those over the threshold marked, the rows' paths following `page`,
    /// the page's address.
    pub(in crate::session_view) fn sections(
        &self,
        mut listed: BTreeMap<ListKind, Vec<HeldRecord<'_>>>,
        page: &str,
    ) -> Vec<List> {
        let mut unreadable = self.records.unreadable().lines();
        let home = project_of(listed.values().flatten());
        let mut sections = Vec::new();
        for kind in KINDS {
            let lines = unreadable.remove(&kind).unwrap_or_default();
            let records = listed.remove(&kind).unwrap_or_default();
            if records.is_empty() && lines.is_empty() {
                continue;
            }
            let agents = if kind == ListKind::ActiveTasks { self.by_agent(&records) } else { Vec::new() };
            if agents.len() > 1 {
                let in_one_project = project_of(records.iter()).is_some();
                let agents = agents.iter().map(|agent| self.work(agent, in_one_project, page)).collect();
                sections.push(List { shown: records.len(), of: records.len(), agents, ..kind.list(lines, Vec::new()) });
                continue;
            }
            let names_agents = records.iter().any(|r| !r.holder.is_own_thread());
            let row = |r: &HeldRecord<'_>| Row { agent: names_agents.then(|| r.agent()), ..self.row_of(r, home, page) };
            sections.push(kind.list(lines, records.iter().map(row).collect()));
        }
        mark_over(&mut sections, self.has_active_principal());
        sections
    }
}

impl HeldRecords {
    /// The records of each section, in the section's order. A question one of the session's agents
    /// asked another, or asked of no one where an agent of the session answers first for it, stands
    /// among the active tasks of that agent alone, since it waits on no one outside the session.
    pub(in crate::session_view) fn listed(&self) -> BTreeMap<ListKind, Vec<HeldRecord<'_>>> {
        let mut lists: BTreeMap<ListKind, Vec<HeldRecord<'_>>> = BTreeMap::new();
        let mut asked_of_agents = BTreeSet::new();
        for holder in &self.holdings {
            for (record, from) in holder.asked_of() {
                if asked_of_agents.insert(record.id) {
                    let entry = Entry::Question(Asked::From(from));
                    lists.entry(ListKind::ActiveTasks).or_default().push(HeldRecord { holder, record, entry });
                }
            }
        }
        for (holder, record, to) in self.asked_by_agents() {
            if !self.person.asked(record, to) && !asked_of_agents.contains(&record.id) {
                let entry = Entry::Question(Asked::To(to));
                lists.entry(ListKind::WaitsOnOthers).or_default().push(HeldRecord { holder, record, entry });
            }
        }
        for (holder, record, _) in self.waiting_on_the_person() {
            let entry = Entry::Question(Asked::You);
            lists.entry(ListKind::WaitsOnYou).or_default().push(HeldRecord { holder, record, entry });
        }
        for holder in self.holdings.iter().chain(&self.left_on_hold) {
            for (record, status) in holder.assigned() {
                let kind = match status.listed_as() {
                    Some(ListedAs::Active) => ListKind::ActiveTasks,
                    Some(ListedAs::Backlog) => ListKind::Backlog,
                    Some(ListedAs::OnHold) => ListKind::OnHold,
                    // No finished task is among those assigned.
                    None => continue,
                };
                lists.entry(kind).or_default().push(HeldRecord { holder, record, entry: Entry::Task(status) });
            }
        }
        if let Some(waiting) = lists.get_mut(&ListKind::WaitsOnYou) {
            waiting.sort_by_key(|r| (r.record.priority, r.record.created, r.record.id));
        }
        lists
    }

    /// When the session last used each of the records that stand in a section, where that is known
    /// ([`HeldRecords::last_use`]).
    pub(in crate::session_view) fn last_uses(&self) -> Vec<i64> {
        self.listed().values().flatten().filter_map(|r| self.last_use(r.record)).collect()
    }

    /// The questions the session's agents asked, each with the principal that asked it and whom it
    /// asks.
    fn asked_by_agents(&self) -> impl Iterator<Item = (&Holding, &Record, &Addressee)> {
        self.holdings.iter().flat_map(|holder| holder.asked_by().map(move |(record, to)| (holder, record, to)))
    }

    /// Those of them that wait on the person: that ask them, and that they have not answered.
    fn waiting_on_the_person(&self) -> impl Iterator<Item = (&Holding, &Record, &Addressee)> {
        self.asked_by_agents().filter(|(_, r, to)| self.person.asked(r, to) && !self.person.answered.contains(&r.id))
    }

    /// The records of `listed` ([`HeldRecords::listed`]) that an active principal of the session holds,
    /// each once: what a retired one left on hold is not among them, nor a question the person has answered.
    pub(in crate::session_view) fn listed_of_active<'a>(
        &self,
        listed: &BTreeMap<ListKind, Vec<HeldRecord<'a>>>,
    ) -> Vec<&'a Record> {
        listed.values().flatten().filter(|r| self.is_active(r.holder.principal)).map(|r| r.record).collect()
    }

    /// The records that could not be read, which [`HeldRecords::listed`] has in no section.
    pub(super) fn unreadable(&self) -> UnreadableRecords {
        let ids = |kind: SectionKind| -> BTreeSet<EntityId> {
            let holders = self.holdings.iter().chain(&self.left_on_hold);
            let of_kind = holders.flat_map(|h| &h.sections).filter(|s| s.kind == kind);
            of_kind.flat_map(|s| s.unreadable.iter().copied()).collect()
        };
        let asked_of_agents = ids(SectionKind::AskedOfYou);
        let asked_of_others = &ids(SectionKind::YouAsked) - &asked_of_agents;
        UnreadableRecords { asked_of_agents, assigned: ids(SectionKind::Assigned), asked_of_others }
    }
}

impl UnreadableRecords {
    /// What each section says of them, by count: a question one of the session's agents asked
    /// another is said where it would stand, among the active tasks of the one it asks. A task that
    /// could not be read is in none of the three lists of tasks, and is said under the first of them.
    fn lines(&self) -> BTreeMap<ListKind, Vec<String>> {
        let mut said: BTreeMap<ListKind, Vec<String>> = BTreeMap::new();
        for (section, ids, which) in [
            (ListKind::ActiveTasks, &self.asked_of_agents, "questions asked of this session's agents"),
            (ListKind::ActiveTasks, &self.assigned, "tasks assigned to this session's agents"),
            (
                ListKind::WaitsOnOthers,
                &self.asked_of_others,
                "questions this session's agents asked, so whom they ask is not known",
            ),
        ] {
            if !ids.is_empty() {
                let line = plain(&format!("fwd could not read {} of the {which}.", ids.len()), LINE_LIMIT);
                said.entry(section).or_default().push(line);
            }
        }
        said
    }
}

impl Held {
    /// `records` by the agent that holds them, in the order of the principals that hold one, so that
    /// a principal that holds none of them changes nothing.
    fn by_agent<'a>(&'a self, records: &'a [HeldRecord<'a>]) -> Vec<AgentRecords<'a>> {
        let mut agents: Vec<AgentRecords<'_>> = Vec::new();
        let holds_one = |p: &&Holding| records.iter().any(|r| r.holder.principal == p.principal);
        for principal in self.records.holdings.iter().filter(holds_one) {
            match agents.iter_mut().find(|agent| agent.first.is_same_agent(principal)) {
                Some(agent) => agent.others.push(principal),
                None => {
                    let theirs = records.iter().filter(|r| r.holder.is_same_agent(principal)).collect();
                    agents.push(AgentRecords { first: principal, others: Vec::new(), records: theirs });
                }
            }
        }
        agents
    }

    /// The work of one agent, `agent`, under its name, and under its projects too unless the
    /// section's agents all work `in_one_project`.
    fn work(&self, agent: &AgentRecords<'_>, in_one_project: bool, page: &str) -> AgentWork {
        let home = project_of(agent.records.iter().copied());
        let what_it_is = agent.each_once(Holding::role_word);
        let projects =
            if in_one_project { Vec::new() } else { agent.each_once(|principal| principal.project.name.clone()) };
        AgentWork {
            id: agent.first.principal,
            title: plain(&and_list(&agent.each_once(|principal| principal.handle.clone())), TITLE_LIMIT),
            tags: what_it_is.iter().chain(&projects).map(|word| Tag::plain(word)).collect(),
            records: agent.records.iter().map(|r| self.row_of(r, home, page)).collect(),
        }
    }

    /// The row of `held`, in a list whose agents' project is `home`.
    fn row_of(&self, held: &HeldRecord<'_>, home: Option<&ProjectRecord>, page: &str) -> Row {
        match held.entry {
            Entry::Question(asked) => self.ask_row(home, held.record, asked, page),
            Entry::Task(status) => self.task_row(home, held.record, status, page),
        }
    }
}

/// The one project the principals that hold `listed` are of, which neither their records' rows nor
/// the agents' names over them need name; none where they are of several, so that each says its own.
fn project_of<'a, 'b>(listed: impl Iterator<Item = &'b HeldRecord<'a>>) -> Option<&'a ProjectRecord>
where
    'a: 'b,
{
    one_project(listed.map(|l| &l.holder.project))
}

/// The one project all of `projects` are, none where they are several or there is none.
pub(in crate::session_view) fn one_project<'a>(
    mut projects: impl Iterator<Item = &'a ProjectRecord>,
) -> Option<&'a ProjectRecord> {
    let first = projects.next()?;
    projects.all(|project| project.record == first.record).then_some(first)
}
