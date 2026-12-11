//! The back-out of the session key, for a build from before it: such a build keys a session by its
//! conversation's id, and finds no principal bound under the desktop app's id, so that every agent
//! of every desktop session would act as no one and be told to name itself. Undone, a session's
//! principals are bound as that build binds them, under the session's latest conversation, each
//! where the rules that bind a principal to an agent allow it there: the back-out is the move to
//! the key run the other way, from the key to that conversation (`moving`). Each principal that is
//! not retired goes back, unless another that is not retired holds its agent's place under that
//! conversation (one the move left behind there, or one an older build bound there since), or,
//! holding lead, unless another leads there. Then each retired one goes back where no principal
//! holds the place, and of several retired ones bound to one agent the one the agent acts as, the
//! one that wrote last. So the back-out never binds a principal that is not retired beside another
//! that is not, which would refuse the agent every command, nor a retired one beside any other.
//!
//! A principal that does not go back stays bound under the key. A build from before the key never
//! carries that subject, so the principal is bound to no agent such a build knows, and its name
//! stays its own; a build with the key finds it again once the session is keyed again, at its next
//! conversation. One that is not retired and stays is said, naming the one that holds its place
//! ([`LeftUnderKey`]); a retired one is not. A principal that is not retired goes back beside a
//! retired one that holds the place already, as at the move, where only one that is not retired
//! keeps it out: a build from before the key has the agent act as the one that is not retired, and
//! it is that build's own older rule that would refuse the agent every command if that one were
//! retired later. Of several retired principals bound to one agent under the key, one of those
//! that stay holds the agent's place there when the session is keyed again, so the one that went
//! back stays under its conversation then, and a build with the key has the agent act as one that
//! stayed.
//!
//! The sessions the back-out undoes are running: their hooks fire at every stop and every batch of
//! tool calls. Until the records of a session's latest conversation are undone, a command of the
//! session is keyed by the session still, finds no principal under the key once the back-out has
//! put it back, and moves it to the key again, as it moves any principal bound under a recorded
//! conversation (`super::catch_up`). So the back-out puts principals back twice. First, for each
//! session a record of which is live, it puts the principals back and undoes the records, those of
//! the latest conversation first, after which no command moves a principal from under that
//! conversation to the key. Then, for every session whose records are all undone, by this run or an
//! earlier one, it puts back once more what is bound under the key: no command that starts once
//! they are undone keys such a session, or moves anything to its key, until the session's next
//! conversation, so what this last pass binds stays, and what it leaves under the key is what the
//! back-out leaves there. A command that was keyed by the session before, and is running still,
//! may yet move a principal to the key behind the last pass, which a later run puts back. A run
//! that was cut off is finished by running the back-out again: the latest conversation is found
//! from all of a session's records, undone or not, so the second run puts the principals back under
//! the same conversation as the first. A session that a new conversation keys again while the
//! back-out runs has live records once more, and is the next run's to undo.
//!
//! The back-out holds whichever build runs next: a conversation whose record is undone, and that
//! has no other, stays keyed by its own id for a build with the key too
//! ([`super::Origin::Undone`]), so that the session's hooks do not key it again before the older
//! build is installed. A build with the key keys the session again at its next conversation, whose
//! first command records it, and records anew the conversations the app's record lists with it,
//! moving their principals as at any first contact; the session is then an ordinary keyed session
//! for the next back-out.

use super::moving::{self, LeftBehind, Why};
use crate::model::{PrincipalView, SessionConversationView};
use crate::ops;
use crate::project_graph::{ProjectGraph, ProjectRecord};
use crate::subject;
use ankurah::EntityId;
use anyhow::Result;
use std::collections::BTreeMap;

/// A session the back-out undid, or one an earlier run undid of which this run put a principal
/// back or left one that is not retired under the key, and what became of the principals bound
/// under its key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Undone {
    /// The session's key.
    pub session: String,
    /// Its latest recorded conversation, whose id the principals that went back are bound under.
    pub conversation: String,
    /// Each principal this run put back: its project's name, its name, and the subject it is bound
    /// to now.
    pub moved: Vec<(String, String, String)>,
    /// Each principal that is not retired and stays bound under the key, for the command to say.
    pub left: Vec<LeftUnderKey>,
}

/// A principal that is not retired and stays bound under its session's key, which the back-out
/// would have bound under the session's latest conversation where the rules forbid it, with the
/// principal that holds its place there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftUnderKey {
    /// The project it is a principal of, by name.
    pub project: String,
    /// Its name.
    pub principal: String,
    /// The subject it stays bound to, its agent's under the session's key.
    pub subject: String,
    /// The name of the principal that holds its place under the session's latest conversation.
    pub held_by: String,
    pub why: Why,
}

impl From<LeftBehind> for LeftUnderKey {
    fn from(LeftBehind { project, principal, subject, held_by, why }: LeftBehind) -> LeftUnderKey {
        LeftUnderKey { project, principal, subject, held_by, why }
    }
}

impl std::fmt::Display for LeftUnderKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let LeftUnderKey { project, principal, subject, held_by, why } = self;
        let since = match why {
            Why::AgentTaken => format!(
                "@{held_by} is bound to the same agent under the session's latest conversation and is not retired: a build from before the key has the agent act as @{held_by}"
            ),
            Why::SecondLead => format!(
                "it holds lead and the session's latest conversation has a lead already, @{held_by}, and a session has one lead: a build from before the key has its agent act as no principal of the project that is not retired"
            ),
        };
        write!(
            f,
            "in project {project}, @{principal} stays bound to {subject}, under its session's key, since {since}, and a build with the key has that agent act as @{principal} again from the session's next conversation"
        )
    }
}

/// A principal the first pass of the back-out put back, by which the last pass tells whether it is
/// still where that pass bound it.
struct PutBack {
    /// Its project's record.
    project: EntityId,
    id: EntityId,
    /// As the back-out gives it ([`Undone::moved`]).
    moved: (String, String, String),
}

/// Puts the principals bound under a principal session's key back under the id of the session's
/// latest recorded conversation (the one the latest first command carried,
/// `model::SessionConversation::first_carried`, among all the session's records, undone or not), in
/// every project, each where the rules that bind a principal allow it there (`moving::plan`, run
/// from the key to that conversation), and undoes every record of the session. Then, for every
/// session whose records are all undone, by this run or an earlier one, it puts back once more what
/// is bound under the key, which a command of the session may have moved there meanwhile and none
/// that starts once the records are undone can. It gives each session it undid whose records are
/// all undone still, and each an earlier run undid of which it put a principal back or left one
/// that is not retired under the key: the principals this run put back that are still where it
/// bound them, and those that are not retired and stay under the key, as the last pass found them.
/// Each project's principals move in a transaction of their own, and each record is undone in its
/// own project's, so that a back-out cut off on the way is finished by running it again.
pub async fn undo(graph: &ProjectGraph) -> Result<Vec<Undone>> {
    let projects = graph.projects().await?;
    let put_back = undo_keyed_sessions(graph, &projects).await?;
    put_back_once_more(graph, &projects, put_back).await
}

/// The back-out's first pass. For each session a record of which is live, it puts the session's
/// principals back under its latest conversation, in each of `projects`, then undoes its live
/// records, those of the latest conversation first: a command of the session moves a principal
/// from under that conversation to the key again only while a record of it is live. It gives what
/// it put back, by the session's key.
async fn undo_keyed_sessions(
    graph: &ProjectGraph,
    projects: &[ProjectRecord],
) -> Result<BTreeMap<String, Vec<PutBack>>> {
    let mut put_back = BTreeMap::new();
    for (session, records) in by_session(graph).await? {
        let mut live = Vec::new();
        for record in &records {
            if record.undone()?.is_none() {
                live.push((record.conversation()?, record));
            }
        }
        let (false, Some(latest)) = (live.is_empty(), latest_of(&records)?) else { continue };
        let mut of_session = Vec::new();
        for project in projects {
            let there = graph.graph_of_project(project);
            let plan = bind(&there, &ops::principals(&there).await?, &session, &latest, &project.name).await?;
            for (p, to) in plan.moves {
                let moved = (project.name.clone(), p.handle()?, to);
                of_session.push(PutBack { project: project.record, id: p.id(), moved });
            }
        }
        live.sort_by_key(|(conversation, _)| *conversation != latest);
        for (_, record) in live {
            let trx = graph.graph_of(record)?.begin();
            trx.edit(record)?.undone()?.set(&Some(crate::now_ms()))?;
            trx.commit().await?;
        }
        put_back.insert(session, of_session);
    }
    Ok(put_back)
}

/// The back-out's last pass. For every session whose records are all undone, by the first pass of
/// this run, which put `first` back, or by an earlier run, it puts back once more, in each of
/// `projects`, what is bound under the session's key, and gives the sessions as [`undo`] gives
/// them. Each project's principals are read once for all the sessions, and again only after a
/// move.
async fn put_back_once_more(
    graph: &ProjectGraph,
    projects: &[ProjectRecord],
    mut first: BTreeMap<String, Vec<PutBack>>,
) -> Result<Vec<Undone>> {
    let mut sessions = Vec::new();
    for (session, records) in by_session(graph).await? {
        let mut all_undone = true;
        for record in &records {
            all_undone &= record.undone()?.is_some();
        }
        // A session that a new conversation keyed again meanwhile has a live record, and is the
        // next run's to undo.
        let (true, Some(conversation)) = (all_undone, latest_of(&records)?) else { continue };
        let put_back_first = first.remove(&session);
        sessions.push((Undone { session, conversation, moved: Vec::new(), left: Vec::new() }, put_back_first));
    }
    for project in projects {
        let there = graph.graph_of_project(project);
        let mut principals = ops::principals(&there).await?;
        for (undone, put_back_first) in &mut sessions {
            // What the first pass put back here counts where no command has moved it since.
            for put_back in put_back_first.iter().flatten().filter(|put_back| put_back.project == project.record) {
                let (.., to) = &put_back.moved;
                if subject::bound_to(&principals, to).iter().any(|p| p.id() == put_back.id) {
                    undone.moved.push(put_back.moved.clone());
                }
            }
            let plan = bind(&there, &principals, &undone.session, &undone.conversation, &project.name).await?;
            if !plan.moves.is_empty() {
                principals = ops::principals(&there).await?;
            }
            for (p, to) in plan.moves {
                undone.moved.push((project.name.clone(), p.handle()?, to));
            }
            undone.left.extend(plan.left.into_iter().map(LeftUnderKey::from));
        }
    }
    // A session an earlier run undid is given only where this run found something to say of it.
    let given = |(undone, put_back_first): &(Undone, Option<Vec<PutBack>>)| {
        put_back_first.is_some() || !undone.moved.is_empty() || !undone.left.is_empty()
    };
    Ok(sessions.into_iter().filter(given).map(|(undone, _)| undone).collect())
}

/// Every record of a conversation of a session, undone or not, by the session's key.
async fn by_session(graph: &ProjectGraph) -> Result<BTreeMap<String, Vec<SessionConversationView>>> {
    let mut sessions: BTreeMap<String, Vec<SessionConversationView>> = BTreeMap::new();
    for record in graph.every_session_conversation().await? {
        sessions.entry(record.session()?).or_default().push(record);
    }
    Ok(sessions)
}

/// The latest conversation among `records`, a session's: the one the latest first command carried.
/// It is found from every record, undone or not, so that a back-out run again after one that was
/// cut off with some of the session's records undone puts the principals back under the same one.
fn latest_of(records: &[SessionConversationView]) -> Result<Option<String>> {
    let mut by_time = Vec::with_capacity(records.len());
    for record in records {
        by_time.push((record.first_carried()?, record.conversation()?));
    }
    Ok(by_time.into_iter().max().map(|(_, conversation)| conversation))
}

/// Plans the way back of `session`'s principals among `principals`, those of the project named
/// `project` whose graph is `there`, from the session's key to its conversation `latest`, and binds
/// those the plan moves, in one transaction.
async fn bind(
    there: &ProjectGraph,
    principals: &[PrincipalView],
    session: &str,
    latest: &str,
    project: &str,
) -> Result<moving::Plan> {
    let plan = moving::plan(principals, &[session.to_string()], latest, None, project)?;
    if !plan.moves.is_empty() {
        let trx = there.begin();
        moving::rebind(&trx, &plan.moves)?;
        trx.commit().await?;
    }
    Ok(plan)
}
