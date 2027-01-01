//! The memories attached to the session as the view shows them, the last of its sections: each open
//! memory attached to any of the session's principals, its own thread's and its subagents', in
//! every project, once. Those of agents that have retired are among them, since what an agent
//! learned outlives its job. The section keeps the order it is given (`memories::attached_to_any`),
//! by when each memory first came to the session, the newest first, and dates each row by the
//! memory's last use, so the ages beside the rows need not run in order: a touch makes an age young
//! and moves no row. A row opens into what the memory says and why it was written down, by whom and
//! when. To show a memory is not to touch it, and nothing here goes by how old one is.

use super::sections::one_project;
use super::text::{plain, unpaged_block, LINE_LIMIT, TITLE_LIMIT};
use super::{Byline, Held, List, ListKind, Row, RowAgent, RowKind, Tag};
use crate::decision_log::date;
use crate::memories::{self, Attached};
use crate::ops::{and_list, text};
use crate::project_graph::{ProjectGraph, ProjectRecord, Whose};
use crate::subject::{self, Agent, Session};
use crate::working_set::Known;
use ankurah::property::{PropertyAccessError, PropertyError};
use ankurah::EntityId;
use anyhow::Result;
use std::collections::BTreeSet;

/// What the section says of its rows where it has any: how they stand and what their ages count, since
/// the ages need not run in the rows' order, which would else read as a fault of it.
const ORDER_AND_AGES: &str = "Newest first. Each age is since the memory was attached or last touched.";

/// An open memory attached to principals of the session.
#[derive(Debug, Clone)]
pub(super) struct AttachedMemory {
    pub(super) id: EntityId,
    pub(super) title: String,
    /// Blank where its title carries everything.
    pub(super) description: String,
    /// Why it was written down.
    pub(super) why: String,
    /// The principal that wrote it down, and when, in milliseconds since the epoch.
    pub(super) writer: EntityId,
    pub(super) written: i64,
    pub(super) project: ProjectRecord,
    /// When it was last touched, in milliseconds since the epoch: the latest moment that one of its
    /// attachments to the session was made or was dated by a touch. Its place among the others goes
    /// by the first of them instead.
    pub(super) touched: Option<i64>,
    /// The principals it is attached to, in the session's order.
    pub(super) to: Vec<SessionPrincipal>,
}

/// A principal of the session, active or retired, as a memory's row tells of it.
#[derive(Debug, Clone)]
pub(super) struct SessionPrincipal {
    pub(super) id: EntityId,
    pub(super) project: ProjectRecord,
    /// Whether it is bound to the session's own thread, not to a subagent.
    pub(super) own_thread: bool,
}

/// The memories attached to the principals of `known` that are bound to an agent of the session
/// `session`, read through the graph of the project `here`, and how many could not be read; none,
/// and nothing read, with no session.
pub(super) async fn attached_to_session(
    graph: &ProjectGraph,
    here: &ProjectRecord,
    known: &Known,
    session: Option<&Session>,
) -> Result<(Vec<AttachedMemory>, usize)> {
    let Some(session) = session else { return Ok((Vec::new(), 0)) };
    let principals = principals_of(known, session);
    let read = memories::attached_to_any(graph, &principals.iter().map(|p| p.id).collect()).await?;
    let (mut attached, mut unreadable) = (Vec::with_capacity(read.listed.len()), read.unreadable.len());
    for memory in &read.listed {
        match AttachedMemory::of(memory, here, &principals) {
            Ok(memory) => attached.push(memory),
            // Said by count in the section, with those the read counted.
            Err(_) => unreadable += 1,
        }
    }
    Ok((attached, unreadable))
}

/// The principals of the session `session`, active and retired, by project, then as
/// `subject::by_name` orders them, as `working_set::read_session` gives those of one thread.
fn principals_of(known: &Known, session: &Session) -> Vec<SessionPrincipal> {
    let mut of_session = Vec::new();
    for (project, principals) in &known.projects {
        let bound = subject::by_name(session.principals(principals));
        of_session.extend(bound.into_iter().map(|p| SessionPrincipal {
            id: p.id(),
            project: project.clone(),
            own_thread: p.subject().ok().flatten().as_deref().and_then(Agent::read).is_some_and(|a| a.is_own_thread()),
        }));
    }
    of_session
}

impl AttachedMemory {
    /// The memory `attached` holds, read through the graph of the project `here`, with those of
    /// `principals`, the session's, that it is attached to.
    fn of(
        attached: &Attached,
        here: &ProjectRecord,
        principals: &[SessionPrincipal],
    ) -> Result<AttachedMemory, PropertyAccessError> {
        let Attached { memory: (placement, (_, title, why, description, made)), project, to } = attached;
        let (mut touched, mut ids) = (None, BTreeSet::new());
        for attachment in to {
            touched = touched.max(Some(attachment.created()?)).max(attachment.last_used()?);
            ids.insert(attachment.to_id()?);
        }
        Ok(AttachedMemory {
            id: placement.id(),
            title: title.title()?,
            description: text(description.description())?,
            why: text(why.reason())?,
            writer: made.by()?.id().map_err(PropertyError::from)?,
            written: made.created()?.unix_millis(),
            // Never as the graph sees it, so that the row says the same whichever project the view is
            // read through.
            project: match project {
                Whose::This => here.clone(),
                Whose::Other(there) => there.clone(),
            },
            touched,
            to: principals.iter().filter(|p| ids.contains(&p.id)).cloned().collect(),
        })
    }

    /// The texts its row opens into, whose references the view reads.
    pub(super) fn texts(&self) -> [&str; 2] {
        [&self.description, &self.why]
    }
}

impl Held {
    /// The section of the memories attached to the session, in the order they were read: their
    /// rows, under a line on their order and their ages ([`ORDER_AND_AGES`]), and how many could not
    /// be read; none for a session with neither. The links of their texts follow `page`, the page's
    /// address.
    pub(super) fn attached_memories(&self, page: &str) -> Option<List> {
        if self.memories.is_empty() && self.unreadable_memories == 0 {
            return None;
        }
        let mut lines = Vec::new();
        if !self.memories.is_empty() {
            lines.push(ORDER_AND_AGES.into());
        }
        if self.unreadable_memories > 0 {
            let n = self.unreadable_memories;
            lines.push(plain(&format!("fwd could not read {n} of the memories attached to this session."), LINE_LIMIT));
        }
        let home = one_project(self.memories.iter().flat_map(|m| &m.to).map(|p| &p.project));
        Some(ListKind::Memories.list(lines, self.memories.iter().map(|m| self.memory_row(home, m, page)).collect()))
    }

    /// The row of `memory`, in a section whose memories are attached to principals of the project
    /// `home`, none where they are of several: titled by its title, tagged with its project where
    /// that is not `home`, and dated by its last use; its lines its description, where it has one,
    /// then why it was written down, attributed to its writer, by name, and the day. It has no page,
    /// and nothing can be done with it here.
    fn memory_row(&self, home: Option<&ProjectRecord>, memory: &AttachedMemory, page: &str) -> Row {
        let why = format!("Why: {}", memory.why);
        let block = |words: &String| unpaged_block(&self.cited.markdown(words, page));
        Row {
            id: memory.id,
            kind: RowKind::Memory,
            title: plain(&memory.title, TITLE_LIMIT),
            title_is_cut: false,
            priority: None,
            about: None,
            agent: self.subagents_attached_to(memory),
            hold_reason: None,
            tags: Tag::of_project(&memory.project, home).into_iter().chain(memory.touched.map(Tag::touched)).collect(),
            age: self.age(memory.touched),
            lines: [&memory.description, &why].into_iter().filter_map(block).collect(),
            attribution: Some(Byline { by: plain(&self.name(memory.writer), TITLE_LIMIT), at: date(memory.written) }),
            holders: None,
            path: None,
            actions: Vec::new(),
        }
    }

    /// The subagents of the session that `memory` is attached to: the name of one, or how many they
    /// are, since several names in the room of one would be cut and read as the first alone; and in
    /// words all of their names, each once, in the session's order. None where it is attached to the
    /// session's own thread too, since a row with no name reads as the own thread's. Each row says so
    /// of its own memory, whatever the rows beside it say, where a row of another section names its
    /// agent once any row beside it is a subagent's.
    fn subagents_attached_to(&self, memory: &AttachedMemory) -> Option<RowAgent> {
        if memory.to.iter().any(|p| p.own_thread) {
            return None;
        }
        let mut names = Vec::new();
        for name in memory.to.iter().map(|p| self.name(p.id)) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        let whose = plain(&format!("attached to {}", and_list(&names)), LINE_LIMIT);
        let name = match &names[..] {
            [one] => plain(one, TITLE_LIMIT),
            several => format!("{} agents", several.len()),
        };
        Some(RowAgent { name, whose })
    }
}
