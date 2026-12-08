//! The back-out of the session key, for a build from before it: such a build keys a session by its
//! conversation's id, and finds no principal bound under the desktop app's id, so that every agent
//! of every desktop session would act as no one and be told to name itself. Undone, each principal
//! is bound as that build binds it, under its session's latest conversation, and that holds
//! whichever build runs next: a conversation whose record is undone, and that has no other, stays
//! keyed by its own id for a build with the key too ([`super::Origin::Undone`]), so that the
//! session's hooks, which run at every stop and every batch of tool calls, do not key it again
//! before the older build is installed. A build with the key keys the session again at its next
//! conversation, whose first command records it, and records anew the conversations the app's
//! record lists with it, moving their principals as at any first contact.

use super::moving;
use crate::model::SessionConversationView;
use crate::ops;
use crate::project_graph::ProjectGraph;
use crate::subject;
use anyhow::Result;
use std::collections::BTreeMap;

/// A session put back under its latest conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Undone {
    /// The session's key.
    pub session: String,
    /// Its latest recorded conversation, whose id its principals are bound under now.
    pub conversation: String,
    /// Each principal moved: its project's name, its name, and the subject it is bound to now.
    pub moved: Vec<(String, String, String)>,
}

/// Puts every principal bound under a Claude Code session's key, retired or not, back under the id
/// of the session's latest recorded conversation (the one the latest first command carried,
/// `model::SessionConversation::first_carried`), in every project, then undoes every record of the
/// session. Each project's principals move in a transaction of their own, and each record is undone
/// in its own project's, so that a back-out cut off on the way is finished by running it again.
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
        let mut moved = Vec::new();
        for project in &projects {
            let there = graph.graph_of_project(project);
            let principals = ops::principals(&there).await?;
            let mut back = Vec::new();
            for p in subject::of_session(&principals, &session) {
                if let Some(to) = p.subject()?.and_then(|bound| subject::under_key(&bound, &latest).transpose()) {
                    back.push((p.clone(), to?));
                }
            }
            if back.is_empty() {
                continue;
            }
            let trx = there.begin();
            moving::rebind(&trx, &back)?;
            trx.commit().await?;
            for (p, to) in back {
                moved.push((project.name.clone(), p.handle()?, to));
            }
        }
        for record in &records {
            let trx = graph.graph_of(record)?.begin();
            trx.edit(record)?.undone()?.set(&Some(crate::now_ms()))?;
            trx.commit().await?;
        }
        undone.push(Undone { session, conversation: latest, moved });
    }
    Ok(undone)
}
