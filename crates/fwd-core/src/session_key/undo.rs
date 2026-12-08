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
//! The back-out holds whichever build runs next: a conversation whose record is undone, and that
//! has no other, stays keyed by its own id for a build with the key too
//! ([`super::Origin::Undone`]), so that the session's hooks, which run at every stop and every
//! batch of tool calls, do not key it again before the older build is installed. A build with the
//! key keys the session again at its next conversation, whose first command records it, and records
//! anew the conversations the app's record lists with it, moving their principals as at any first
//! contact.

use super::moving::{self, LeftBehind, Why};
use crate::model::SessionConversationView;
use crate::ops;
use crate::project_graph::ProjectGraph;
use anyhow::Result;
use std::collections::BTreeMap;

/// A session whose records the back-out undid, and what became of the principals bound under its
/// key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Undone {
    /// The session's key.
    pub session: String,
    /// Its latest recorded conversation, whose id the principals that went back are bound under.
    pub conversation: String,
    /// Each principal that went back: its project's name, its name, and the subject it is bound to
    /// now.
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

/// Puts the principals bound under a principal session's key back under the id of the session's
/// latest recorded conversation (the one the latest first command carried,
/// `model::SessionConversation::first_carried`), in every project, each where the rules that bind a
/// principal allow it there (`moving::plan`, run from the key to that conversation), then undoes
/// every record of the session. It gives, for each session, the principals that went back and
/// those that are not retired and stay under the key. Each project's principals move in a
/// transaction of their own, and each record is undone in its own project's, so that a back-out cut
/// off on the way is finished by running it again.
pub async fn undo(graph: &ProjectGraph) -> Result<Vec<Undone>> {
    let mut sessions: BTreeMap<String, Vec<SessionConversationView>> = BTreeMap::new();
    for record in graph.every_session_conversation().await? {
        if record.undone()?.is_none() {
            sessions.entry(record.session()?).or_default().push(record);
        }
    }
    let projects = graph.projects().await?;
    let mut undone = Vec::new();
    for (session, records) in sessions {
        let mut by_time = Vec::with_capacity(records.len());
        for r in &records {
            by_time.push((r.first_carried()?, r.conversation()?));
        }
        let Some((_, latest)) = by_time.into_iter().max() else { continue };
        let (mut moved, mut left) = (Vec::new(), Vec::new());
        for project in &projects {
            let there = graph.graph_of_project(project);
            let under_key = std::slice::from_ref(&session);
            let plan = moving::plan(&ops::principals(&there).await?, under_key, &latest, None, &project.name)?;
            if !plan.moves.is_empty() {
                let trx = there.begin();
                moving::rebind(&trx, &plan.moves)?;
                trx.commit().await?;
            }
            for (p, to) in plan.moves {
                moved.push((project.name.clone(), p.handle()?, to));
            }
            left.extend(plan.left.into_iter().map(LeftUnderKey::from));
        }
        for record in &records {
            let trx = graph.graph_of(record)?.begin();
            trx.edit(record)?.undone()?.set(&Some(crate::now_ms()))?;
            trx.commit().await?;
        }
        undone.push(Undone { session, conversation: latest, moved, left });
    }
    Ok(undone)
}
