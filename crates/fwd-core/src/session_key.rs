//! The key of a principal session, which every subject of its agents holds
//! (`subject::claude_code`), so that the session outlives its conversations (docs/DECISIONS.md,
//! D276: "a session is the unit of work that outlives a conversation"; D277, and D278, which amends
//! it). A principal session is the session an agent's identity stays with across its conversations
//! (D280): in the Claude desktop app a row in the app's sidebar, to which the app gives one id for
//! as long as the session lasts, and inside which it starts a new conversation, with a new id, when
//! the person goes back to an earlier message and carries on from there, and at a `/clear`; in a
//! terminal, where no id outlives a conversation, it lasts as long as its one conversation. A
//! session's key is the app's id where a command carries it and the app vouches for the command's
//! conversation, else the conversation's id, as every key was before the app's id was read, and as
//! a session in a terminal keeps it. [`Key`] says which it is, and why.
//!
//! The app's id alone is not trusted: an engine that an agent starts from inside a session (`claude
//! -p` from a Bash command) inherits the session's app id, and nothing it exposes tells it from the
//! session's own engine. The caller reads the app's own record of the session ([`AppRecord`]; the
//! CLI reads it, crates/fwd/src/claude_code/app_record.rs, and the daemon never does) where the
//! graph cannot answer: for a conversation no command has recorded, at each command until one
//! does, and for a conversation recorded for another session than the one the command carries. The
//! first command that carries a conversation's id and its session's key together, vouched for,
//! records the conversation for the session (`model::SessionConversation`), and with it every
//! conversation the app's record lists for the session that no command has recorded; every later
//! command, hook or address that names one of them finds the session through its record. As it
//! records them it moves to the key the principals bound under their ids, as every principal was
//! bound before, retired ones included (`moving`), and a command that finds none under the key that
//! is not retired moves one bound to its agent under a recorded conversation's id, and says so
//! ([`catch_up`]): one bound there since, or one the move left behind, once the principal that
//! kept it out is retired. So a command that only reads, `fwd whoami` or `fwd context` among them,
//! may write both. fwd never infers that a conversation belongs to a session: it joins one only
//! where the app's record of that session lists it, so a session forked from another never takes
//! its principals. The back-out ([`undo`]) puts a session's principals back under its latest
//! conversation, by the move's own rules, for a build from before the key.

mod moving;
mod undo;

pub use moving::{LeftBehind, Why};
pub use undo::{undo, LeftUnderKey, Undone};

use crate::model::{PrincipalView, SessionConversation, SessionConversationView};
use crate::ops;
use crate::project_graph::ProjectGraph;
use crate::subject;
use anyhow::Result;
use std::collections::BTreeSet;

/// The key of a principal session, and where it comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key {
    pub id: String,
    pub origin: Origin,
}

/// Where a session's key comes from, which says whether fwd keeps the session across its
/// conversations, and why not where it does not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// The desktop app's id for the session, which outlives its conversations: the app's record
    /// lists the conversation, a command recorded it for the session, or the session was named by
    /// that key.
    App,
    /// The conversation's own id: the command carried no app id, as in a terminal, or named a
    /// conversation no command has recorded.
    Conversation,
    /// The conversation's own id, though the command carried `app_session`, the app's id for the
    /// session it runs in, for the reason `why`; `known` says whether fwd knows that session, some
    /// conversation being recorded for it.
    NotVouched { app_session: String, why: NotVouched, known: bool },
    /// The conversation's own id, since the back-out undid its record ([`undo`]): it stays keyed so,
    /// as a build from before the key keys it, whichever build runs next, and the app's record is
    /// not read for it. `app_session` is the app's id the command carried, if it carried one.
    Undone { app_session: Option<String> },
}

impl Origin {
    /// Whether the key is a conversation's own id inside a desktop session fwd knows, while the app's
    /// record of that session does not list the conversation: as in the moments after a rewind or a
    /// `/clear` before the app writes the new conversation down, when the session's own agents are
    /// about to find their principals again and act for no one meanwhile.
    pub fn awaits_the_app(&self) -> bool {
        self.awaiting_the_app().is_some()
    }

    /// What an agent whose key awaits the app ([`Origin::awaits_the_app`]) is told, where it holds
    /// nothing (`fwd context`) and where it is refused a write or a read of its own inbox or tasks:
    /// that its conversation is one of a desktop session whose agents fwd knows, that the app has not
    /// written it down, and that the session's own agents wait while an engine started from inside
    /// the session names itself. One sentence, without a capital, for each reader to place.
    pub fn awaiting_the_app(&self) -> Option<String> {
        let Origin::NotVouched { app_session, why, known: true } = self else { return None };
        Some(format!(
            "this conversation runs inside the desktop session {app_session}, whose agents fwd knows, but the desktop app's record of that session {}, so fwd acts as none of them here: after going back to an earlier message or a /clear, the session's own agents run the command again shortly, once the app has written the conversation down, and name nothing; an engine started from inside the session is an agent of its own, and names itself with `fwd principal add <name> --role <role>`",
            why.words()
        ))
    }
}

/// Why the app's id a command carried is not its session's key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotVouched {
    /// The app's record of the session lists other conversations, not this one: an engine started
    /// from inside the session, or the session's own engine before the app has written down the
    /// conversation it started.
    NotListed,
    /// The app's record of the session lists no conversation at all, as records over 170 days old
    /// can.
    ListsNone,
    /// No copy of the app's record of the session could be read.
    Unread,
}

impl NotVouched {
    /// Why, as a sentence says it after "the desktop app's record of the session".
    pub fn words(self) -> &'static str {
        match self {
            NotVouched::NotListed | NotVouched::ListsNone => "does not list this conversation",
            NotVouched::Unread => "could not be read",
        }
    }
}

/// What the Claude desktop app's own record of a session says of its conversations, as the CLI
/// reads it (crates/fwd/src/claude_code/app_record.rs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppRecord {
    /// No copy of the record could be read as a record of the session.
    Unread,
    /// The conversations the record lists for the session, the latest first.
    Lists(Vec<String>),
}

impl AppRecord {
    /// Whether the record lists `conversation`, which vouches that it is the session's.
    pub fn lists(&self, conversation: &str) -> bool {
        matches!(self, AppRecord::Lists(listed) if listed.iter().any(|c| c == conversation))
    }

    /// Why, where the record does not list a conversation.
    fn not_vouched(&self) -> NotVouched {
        match self {
            AppRecord::Unread => NotVouched::Unread,
            AppRecord::Lists(listed) if listed.is_empty() => NotVouched::ListsNone,
            AppRecord::Lists(_) => NotVouched::NotListed,
        }
    }
}

/// A conversation fwd records for one session while the desktop app's record of another lists it,
/// or that two commands recording it at once recorded for two: fwd does not guess which session it
/// belongs to, and acts as no agent of either from it.
#[derive(Debug, thiserror::Error)]
#[error(
    "the Claude Code conversation {conversation} belongs to {} sessions, {}, and fwd does not guess which, so a command that carries it acts as no agent of either",
    .sessions.len(),
    .sessions.iter().cloned().collect::<Vec<_>>().join(" and ")
)]
pub struct SessionsDisagree {
    pub conversation: String,
    /// Each session as the sentence names it: its key, and whether fwd records the conversation for
    /// it or the app's record of it lists it.
    pub sessions: BTreeSet<String>,
}

/// The key of the session `id` names, where a person or a command names a session without being one
/// of its agents (`fwd context --session`, the session view and its address): the session a
/// conversation `id` is recorded for; `id` itself where it is the key of a session some conversation
/// is recorded for; else `id`, a conversation no command has recorded, keyed by its own id.
pub async fn named(graph: &ProjectGraph, id: &str) -> Result<Key> {
    let records = Records::of(graph, id).await?;
    if let Some(session) = records.session(id)? {
        return Ok(Key { id: session, origin: Origin::App });
    }
    let origin = match (known(graph, id).await?, records.undone) {
        (true, _) => Origin::App,
        (false, true) => Origin::Undone { app_session: None },
        (false, false) => Origin::Conversation,
    };
    Ok(Key { id: id.to_string(), origin })
}

/// The session a command's ids name: its key, and what the command writes where it is the first to
/// carry its conversation with the key ([`Recording::write`]).
#[derive(Debug)]
pub struct Found {
    pub key: Key,
    pub recording: Option<Recording>,
}

impl From<Key> for Found {
    fn from(key: Key) -> Found {
        Found { key, recording: None }
    }
}

/// Finds the session a command runs in that carries the conversation `conversation` and, where the
/// Claude desktop app hosts the session, the app's id for it, `app_session`, reading the graph
/// alone: what is to be recorded the caller writes, as a write, with [`Recording::write`].
/// `read_app` reads the app's own record of a session, by its app id, only where the graph cannot
/// answer.
///
/// - A conversation recorded for the session the command carries the app's id of, or for any
///   session where the command carries none, is that session's; the first command that carries one
///   recorded from the app's list dates its record ([`SessionConversation::first_carried`]).
/// - One whose record the back-out undid, and that has no other, keeps its own id, whatever the
///   app's record says ([`Origin::Undone`]).
/// - One recorded for one session and listed by the app's record of the session the command carries
///   is refused ([`SessionsDisagree`]); one that record does not list keeps its own id.
/// - One recorded for no session is the app's session's where the app's record lists it, to be
///   recorded with the other conversations that record lists; otherwise it keeps its own id, as
///   outside the app.
pub async fn find(
    graph: &ProjectGraph,
    conversation: &str,
    app_session: Option<&str>,
    read_app: impl FnOnce(&str) -> AppRecord,
) -> Result<Found> {
    let records = Records::of(graph, conversation).await?;
    let recorded = records.session(conversation)?;
    let app = match (&recorded, app_session) {
        (Some(session), None) => return Ok(records.carried(session)),
        (Some(session), Some(app)) if session == app => return Ok(records.carried(session)),
        (None, _) if records.undone => {
            let origin = Origin::Undone { app_session: app_session.map(str::to_string) };
            return Ok(Key { id: conversation.to_string(), origin }.into());
        }
        (_, Some(app)) => app,
        (None, None) => return Ok(Key { id: conversation.to_string(), origin: Origin::Conversation }.into()),
    };
    let record = read_app(app);
    match (recorded, &record) {
        (Some(session), record) if record.lists(conversation) => Err(SessionsDisagree {
            conversation: conversation.to_string(),
            sessions: BTreeSet::from([
                format!("{session}, for which fwd records it"),
                format!("{app}, whose record in the desktop app lists it"),
            ]),
        }
        .into()),
        (None, AppRecord::Lists(listed)) if record.lists(conversation) => {
            let recording = Recording::Conversations {
                session: app.to_string(),
                carried: conversation.to_string(),
                listed: listed.clone(),
            };
            Ok(Found { key: Key { id: app.to_string(), origin: Origin::App }, recording: Some(recording) })
        }
        _ => {
            let (why, known) = (record.not_vouched(), known(graph, app).await?);
            let origin = Origin::NotVouched { app_session: app.to_string(), why, known };
            Ok(Key { id: conversation.to_string(), origin }.into())
        }
    }
}

/// What a command writes as it finds its session ([`find`]).
#[derive(Debug)]
pub enum Recording {
    /// The first command that carries a conversation with its session's key, vouched for: the
    /// conversation it carried, and the others the app's record lists for the session, latest first.
    Conversations { session: String, carried: String, listed: Vec<String> },
    /// The first command that carries a conversation recorded from the app's list: its records, to
    /// be dated, so that the graph knows the latest of the session's conversations.
    FirstCarried(Vec<SessionConversationView>),
}

impl Recording {
    /// Dates the records of a conversation a command carries for the first time; or records for the
    /// session the carried conversation, and each conversation the app's record lists that has no
    /// record but one the back-out undid (one recorded for another session is left alone), and
    /// moves to the key the principals bound under their ids, in every project, the carried
    /// conversation's first, then the others', latest first (`moving`). The moves of every project
    /// and the records are one transaction, made in the graph of the project `graph` is of, which
    /// binds the principals of the other projects where they are
    /// (`ProjectTransaction::rebind_of_any_project`), and which the daemon's store commits whole or
    /// not at all. A command that fails before the commit is made leaves no principal moved and no
    /// conversation recorded; a command whose answer is lost once it is made reports a failure,
    /// though every principal is moved and every conversation recorded. Either way the next command
    /// that carries the conversation finds the session recorded, or makes the first contact anew.
    /// Moved project by project, a command cut off between two would leave a principal bound under
    /// the key while no record names the session, where the back-out, which finds the sessions by
    /// their records (`undo`), would leave it. Two first commands at once may both record, and the
    /// duplicates name one session, which is harmless. Two that carry different conversations of
    /// the session may each move to one agent the principal bound under the conversation it
    /// carries, and leave both bound to that agent. Where both are retired, the agent acts as the
    /// one that wrote last. Where neither is, every command that carries the agent's subject is
    /// refused from then on, listing them, as after two `fwd principal add`s at once, until one
    /// that does not carry it retires one of them: the person's, another agent's, or one of the
    /// agent's own that the plugin did not stamp, with `--as` typed (`subject::principal_of`). It
    /// gives what it left behind, for the command to say.
    pub async fn write(self, graph: &ProjectGraph) -> Result<Vec<LeftBehind>> {
        let (session, carried, listed) = match self {
            Recording::Conversations { session, carried, listed } => (session, carried, listed),
            Recording::FirstCarried(records) => {
                for record in &records {
                    let trx = graph.graph_of(record)?.begin();
                    trx.edit(record)?.first_carried()?.set(&Some(crate::now_ms()))?;
                    trx.commit().await?;
                }
                return Ok(Vec::new());
            }
        };
        let mut sources = Vec::new();
        for conversation in std::iter::once(&carried).chain(listed.iter().filter(|c| **c != carried)) {
            let unrecorded = match recorded(graph, conversation).await {
                Ok(session) => session.is_none(),
                // A listed conversation two sessions claim is left alone, as one another claims is;
                // the carried one's refusal stands.
                Err(error) if *conversation != carried && error.is::<SessionsDisagree>() => false,
                Err(error) => return Err(error),
            };
            if unrecorded {
                sources.push(conversation.clone());
            }
        }
        let (mut in_other_projects, mut left) = (Vec::new(), Vec::new());
        let projects = graph.projects().await?;
        for project in projects.iter().filter(|p| p.record != graph.record()) {
            let there = graph.graph_of_project(project);
            let plan = moving::plan(&ops::principals(&there).await?, &sources, &session, None, &project.name)?;
            in_other_projects.extend(plan.moves);
            left.extend(plan.left);
        }
        let here = project_name(&projects, graph);
        let plan = moving::plan(&ops::principals(graph).await?, &sources, &session, None, &here)?;
        let trx = graph.begin();
        for (principal, to) in &in_other_projects {
            trx.rebind_of_any_project(principal, to)?;
        }
        moving::rebind(&trx, &plan.moves)?;
        for conversation in &sources {
            let record = SessionConversation {
                project: graph.project(),
                conversation: conversation.clone(),
                session: session.clone(),
                first_carried: (*conversation == carried).then(crate::now_ms),
                undone: None,
            };
            trx.create(&record).await?;
        }
        trx.commit().await?;
        left.extend(plan.left);
        Ok(left)
    }
}

/// What [`catch_up`] found to move, to commit as a write ([`CatchUp::commit`]), and what it would
/// leave behind, for the command to say.
#[derive(Debug, Default)]
pub struct CatchUp {
    moves: Vec<(PrincipalView, String)>,
    /// Each principal that is not retired among those it moves, for the command to say once it has
    /// moved them.
    caught_up: Vec<CaughtUp>,
    pub left: Vec<LeftBehind>,
}

impl CatchUp {
    /// Whether it moves a principal.
    pub fn moves(&self) -> bool {
        !self.moves.is_empty()
    }

    /// Binds what it moves to the agent's subject, in one transaction, and gives each principal
    /// that is not retired among them, for the command to say that its agent acts as it now. A
    /// retired one it moves is not said, as one that stays is not: it writes nothing.
    pub async fn commit(self, graph: &ProjectGraph) -> Result<Vec<CaughtUp>> {
        if self.moves.is_empty() {
            return Ok(Vec::new());
        }
        let trx = graph.begin();
        moving::rebind(&trx, &self.moves)?;
        trx.commit().await?;
        Ok(self.caught_up)
    }
}

/// A principal that is not retired that [`catch_up`] moves to its agent's subject under its
/// session's key, for the command that moves it to say. The agent acts as that principal from the
/// command on, and nothing else tells it so: the principal may be one the move to the key left
/// behind, of which the agent was told that it acts as another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaughtUp {
    /// The project it is a principal of, by name.
    pub project: String,
    /// Its name.
    pub principal: String,
    /// The conversation of the session whose id it was bound under.
    pub conversation: String,
    /// The subject it is bound to now, its agent's under the session's key.
    pub subject: String,
}

impl std::fmt::Display for CaughtUp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let CaughtUp { project, principal, conversation, subject } = self;
        write!(
            f,
            "in project {project}, @{principal} was bound under the conversation {conversation} of its session, and is bound to {subject} now, the same agent under the session's key, where no principal that is not retired was bound: the agent acts as @{principal} now"
        )
    }
}

/// Where no principal of `graph`'s project that is not retired is bound to `subject`, an agent's
/// under its session's key, finds the one to move to it: one bound to the same agent under a
/// conversation recorded for the session. An older build bound one there, an agent named itself
/// there while the app's record did not list its conversation yet, or the move to the key left one
/// behind, which moves once the principal that kept it out is retired. The one under the latest
/// conversation comes first: the conversations are taken by the time a first command carried each,
/// the latest first and those no command has carried last, then by id, the greater first, as the
/// back-out finds a session's latest (`undo`), so that the order is the same in whatever order
/// their records are read; a conversation that has several records, as two first commands at once
/// leave one ([`Recording::write`]), is taken once, by the latest of them. A retired one moves
/// only where no principal is bound to `subject` and none that is not retired moves, as at first
/// contact (`moving`). What it moves that is not retired is the command's to say once it has moved
/// it ([`CaughtUp`]). A conversation that a live record gives to another session as well is no
/// source: a principal bound under its id stays there, unsaid, as first contact leaves such a
/// conversation alone ([`Recording::write`]), since fwd does not guess whose it is
/// ([`SessionsDisagree`]). It writes nothing.
///
/// It reads nothing beyond `principals`, the project's, which the command read to find its own,
/// unless a principal is bound to the same agent id under another subject: one that is not retired,
/// or, while no principal is bound to `subject`, a retired one. Whether that subject names a
/// conversation of this session it cannot tell without reading, so it then reads the conversations
/// recorded for the session. Only where the subject names one of them does it read that
/// conversation's records, of whichever session, and, where they name this one alone, the node's
/// projects, for the project's name in what the command says, and plan the move. A subagent's id
/// is its own, so a subagent that never named itself pays nothing more. A session's own thread has
/// the same id in every session ([`subject::MAIN`]), so one that acts as no principal that is not
/// retired pays the read of its session's conversations at each of its commands wherever a
/// principal that is not retired is bound to another session's own thread in the project, and,
/// while no principal is bound to its own subject, wherever a retired one is.
pub async fn catch_up(graph: &ProjectGraph, subject: &str, principals: &[PrincipalView]) -> Result<CatchUp> {
    let (Some(key), Some(agent)) = (subject::session_of(subject), subject::agent_of(subject)) else {
        return Ok(CatchUp::default());
    };
    let vacant = subject::bound_to(principals, subject).is_empty();
    // The ids under which a principal that could move is bound to this agent's id, each the session
    // part of its subject, whichever session's it is.
    let mut elsewhere = BTreeSet::new();
    for p in principals {
        let Some(bound) = p.subject().ok().flatten() else { continue };
        if bound != subject && subject::agent_of(&bound) == Some(agent) && (vacant || p.active().unwrap_or(false)) {
            elsewhere.extend(subject::session_of(&bound).map(str::to_string));
        }
    }
    if elsewhere.is_empty() {
        return Ok(CatchUp::default());
    }
    let mut records = live(graph.conversations_of_session(key).await?)?;
    // The latest first, and by id where no time tells two apart, as for those no command has
    // carried, which would else fall in the order their records are read in.
    records.sort_by(|a, b| (b.first_carried, &b.conversation).cmp(&(a.first_carried, &a.conversation)));
    // A conversation that two first commands recorded at once has a record from each
    // (`Recording::write`), and is taken once, where the latest of them comes: taken at each, the
    // plan would come twice to the principals bound under it, and give twice each one it moves
    // or leaves behind.
    let mut taken = BTreeSet::new();
    records.retain(|record| taken.insert(record.conversation.clone()));
    // Of those conversations, a principal that could move is bound under the ones `elsewhere`
    // holds, and the plan would take nothing from under the others. Each of them is a source where
    // its own records, of whichever session, give it to this session alone: one that a live record
    // gives to another session as well is left alone and unsaid, as first contact leaves it
    // (`Recording::write`), since fwd does not guess whose it is.
    let mut sources = Vec::new();
    for Live { conversation, .. } in records.into_iter().filter(|record| elsewhere.contains(&record.conversation)) {
        match recorded(graph, &conversation).await {
            Ok(session) if session.as_deref() == Some(key) => sources.push(conversation),
            // No record of it is live any more: the back-out undid it since the session's were read.
            Ok(_) => {}
            Err(error) if error.is::<SessionsDisagree>() => {}
            Err(error) => return Err(error),
        }
    }
    if sources.is_empty() {
        return Ok(CatchUp::default());
    }
    let here = project_name(&graph.projects().await?, graph);
    let plan = moving::plan(principals, &sources, key, Some(agent), &here)?;
    let mut caught_up = Vec::new();
    for (p, to) in &plan.moves {
        let conversation = p.subject()?.as_deref().and_then(subject::session_of).map(str::to_string);
        if let (true, Some(conversation)) = (p.active()?, conversation) {
            caught_up.push(CaughtUp {
                project: here.clone(),
                principal: p.handle()?,
                conversation,
                subject: to.clone(),
            });
        }
    }
    Ok(CatchUp { moves: plan.moves, caught_up, left: plan.left })
}

/// The name of the project `graph` is of, among `projects`, as a sentence names it.
fn project_name(projects: &[crate::project_graph::ProjectRecord], graph: &ProjectGraph) -> String {
    projects.iter().find(|p| p.record == graph.record()).map(|p| p.name.clone()).unwrap_or_default()
}

/// A record of a conversation of a session, as the reads here take it.
struct Live {
    conversation: String,
    first_carried: Option<i64>,
}

/// The records of `views` that are not undone.
fn live(views: Vec<SessionConversationView>) -> Result<Vec<Live>> {
    let mut kept = Vec::new();
    for v in views {
        if v.undone()?.is_none() {
            kept.push(Live { conversation: v.conversation()?, first_carried: v.first_carried()? });
        }
    }
    Ok(kept)
}

/// What the graph records of a conversation, wherever it was recorded, from one read of its records.
struct Records {
    /// The sessions its records that are not undone name.
    sessions: BTreeSet<String>,
    /// Whether the back-out undid a record of it.
    undone: bool,
    /// Its records that are not undone, where none is dated by a command that carried it.
    undated: Vec<SessionConversationView>,
}

impl Records {
    async fn of(graph: &ProjectGraph, conversation: &str) -> Result<Records> {
        let mut records = Records { sessions: BTreeSet::new(), undone: false, undated: Vec::new() };
        let mut dated = false;
        for view in graph.sessions_of_conversation(conversation).await? {
            if view.undone()?.is_some() {
                records.undone = true;
                continue;
            }
            records.sessions.insert(view.session()?);
            match view.first_carried()? {
                Some(_) => dated = true,
                None => records.undated.push(view),
            }
        }
        if dated {
            records.undated.clear();
        }
        Ok(records)
    }

    /// The key of the session the conversation is recorded for; none when no record of it is live.
    /// Recorded for several, it is refused ([`SessionsDisagree`]).
    fn session(&self, conversation: &str) -> Result<Option<String>> {
        match self.sessions.len() {
            0 | 1 => Ok(self.sessions.first().cloned()),
            _ => {
                let sessions = self.sessions.iter().map(|s| format!("{s}, for which fwd records it")).collect();
                Err(SessionsDisagree { conversation: conversation.to_string(), sessions }.into())
            }
        }
    }

    /// What a command that carries the conversation, recorded for `session`, finds: the session's
    /// key, and its records to date where no command that carried it has.
    fn carried(self, session: &str) -> Found {
        let key = Key { id: session.to_string(), origin: Origin::App };
        let recording = (!self.undated.is_empty()).then_some(Recording::FirstCarried(self.undated));
        Found { key, recording }
    }
}

/// The key of the session the conversation `conversation` is recorded for, wherever it was
/// recorded; none when no record of it is live. Recorded for several, it is refused
/// ([`SessionsDisagree`]).
async fn recorded(graph: &ProjectGraph, conversation: &str) -> Result<Option<String>> {
    Records::of(graph, conversation).await?.session(conversation)
}

/// Whether fwd knows the session whose key is `session`: some conversation is recorded for it.
async fn known(graph: &ProjectGraph, session: &str) -> Result<bool> {
    Ok(!live(graph.conversations_of_session(session).await?)?.is_empty())
}
