//! The key of a Claude Code session, which every subject of its agents holds
//! (`subject::claude_code`), so that a session outlives its conversations (docs/DECISIONS.md, D276:
//! "a session is the unit of work that outlives a conversation"; D277). The Claude desktop app
//! gives a session one id for as long as the session lasts, and starts a new conversation, with a
//! new id, inside it when the person goes back to an earlier message and carries on from there, and
//! at a `/clear`. A session's key is the app's id where a command carries it and the app vouches for
//! the command's conversation, else the conversation's id, as every key was before the app's id was
//! read, and as a session in a terminal keeps it.
//!
//! The app's id alone is not trusted: an engine that an agent starts from inside a session (`claude
//! -p` from a Bash command) inherits the session's app id, and nothing it exposes tells it from the
//! session's own engine. The caller says whether the app's own record of the session lists the
//! conversation (the CLI reads that record, crates/fwd/src/claude_code/app_record.rs; the daemon
//! never does), and is asked once per conversation: the first command that carries a conversation's
//! id and its session's key together, vouched for, records the conversation for the session
//! (`model::SessionConversation`), and every later command, hook or address that names the
//! conversation finds the session through that record. As it records the conversation it moves,
//! once, each principal bound under the conversation's own id, as every principal was bound before,
//! to the key. fwd never infers that a conversation belongs to a session: one joins a session only
//! where a command carried both, so a session forked from another never takes its principals.

use crate::model::{PrincipalView, SessionConversation};
use crate::ops;
use crate::project_graph::{ProjectGraph, ProjectTransaction};
use crate::subject::{self, AgentIds};
use anyhow::Result;
use std::collections::BTreeSet;

/// A conversation recorded for more than one session, which only two commands recording it at once,
/// carrying different keys, can make: fwd does not guess which the conversation belongs to.
#[derive(Debug, thiserror::Error)]
#[error(
    "the Claude Code conversation {conversation} is recorded for {} sessions, {}, and fwd does not guess which of them it belongs to",
    .sessions.len(),
    .sessions.iter().cloned().collect::<Vec<_>>().join(" and ")
)]
pub struct RecordedForSeveral {
    pub conversation: String,
    pub sessions: BTreeSet<String>,
}

/// The key of the session `id` names, where a person or a command names a session without being one
/// of its agents (`fwd prime --session`, the session view and its address): the key of the session
/// a recorded conversation `id` belongs to, else `id` itself, which is a session's key or the id of a
/// conversation no command has recorded.
pub async fn named(graph: &ProjectGraph, id: &str) -> Result<String> {
    Ok(recorded(graph, id).await?.unwrap_or_else(|| id.to_string()))
}

/// The subject of the agent `ids` names: `claude-code:<key>/<agent>`, the key that of the session it
/// runs in ([`of_command`]).
pub async fn subject_of(
    graph: &ProjectGraph,
    ids: &AgentIds,
    app_vouches: impl FnOnce(&str, &str) -> bool,
) -> Result<String> {
    let key = of_command(graph, &ids.conversation, ids.app_session.as_deref(), app_vouches).await?;
    subject::claude_code(&key, &ids.agent)
}

/// The key of the session a command runs in that carries the conversation `conversation` and, where
/// the Claude desktop app hosts the session, the app's id for it, `app_session`. `app_vouches(app,
/// conversation)` says whether the app's own record of the session `app` lists the conversation,
/// and is asked only where no command has recorded the conversation yet.
///
/// - A conversation recorded for the session the command carries the app's id of, or for any
///   session where the command carries none, is that session's.
/// - One recorded for another session than the app's id names is the app's session's where the app
///   vouches for it, as a session forked from the recorded one would be, and never the recorded
///   one's; otherwise the key is the conversation's id.
/// - One recorded for no session is the app's session's where the app vouches for it, and the
///   command records it for that session, moving the principals bound under its id
///   ([`record_conversation`]);
///   otherwise the key is the conversation's id, as for a command outside the app.
pub async fn of_command(
    graph: &ProjectGraph,
    conversation: &str,
    app_session: Option<&str>,
    app_vouches: impl FnOnce(&str, &str) -> bool,
) -> Result<String> {
    let recorded = recorded(graph, conversation).await?;
    let app = match (&recorded, app_session) {
        (Some(session), None) => return Ok(session.clone()),
        (Some(session), Some(app)) if session == app => return Ok(session.clone()),
        (_, Some(app)) => app,
        (None, None) => return Ok(conversation.to_string()),
    };
    if !app_vouches(app, conversation) {
        return Ok(conversation.to_string());
    }
    if recorded.is_none() {
        record_conversation(graph, conversation, app).await?;
    }
    Ok(app.to_string())
}

/// The key of the session the conversation `conversation` is recorded for, wherever it was
/// recorded; none when no command recorded it.
async fn recorded(graph: &ProjectGraph, conversation: &str) -> Result<Option<String>> {
    let records = graph.sessions_of_conversation(conversation).await?;
    let mut sessions = records.iter().map(|r| r.session()).collect::<Result<BTreeSet<String>, _>>()?;
    match sessions.len() {
        0 | 1 => Ok(sessions.pop_first()),
        _ => Err(RecordedForSeveral { conversation: conversation.to_string(), sessions }.into()),
    }
}

/// Records `conversation` for the session whose key is `key`, and moves to the key each principal
/// bound under the conversation's own id, in every project ([`moving`]), so that the agent acts as
/// the principal it had: the other projects' first, each in a transaction of its own, then those of
/// the project the command runs in, in one transaction with the record. A command that fails on the
/// way leaves the conversation unrecorded, and the next command that carries it finishes the move.
async fn record_conversation(graph: &ProjectGraph, conversation: &str, key: &str) -> Result<()> {
    for project in graph.projects().await? {
        if project.record == graph.record() {
            continue;
        }
        let there = graph.graph_of_project(&project);
        let moves = moving(&there, conversation, key).await?;
        if !moves.is_empty() {
            let trx = there.begin();
            rebind(&trx, &moves)?;
            trx.commit().await?;
        }
    }
    let moves = moving(graph, conversation, key).await?;
    let trx = graph.begin();
    rebind(&trx, &moves)?;
    let record = SessionConversation {
        project: graph.project(),
        conversation: conversation.to_string(),
        session: key.to_string(),
    };
    trx.create(&record).await?;
    trx.commit().await?;
    Ok(())
}

/// The principals of `graph`'s project bound to an agent under the conversation's own id, each with
/// its subject under `key`, where no principal of the project is bound to that subject yet: one
/// that is keeps the agent's later commands, and two bound to one agent would refuse them.
async fn moving(graph: &ProjectGraph, conversation: &str, key: &str) -> Result<Vec<(PrincipalView, String)>> {
    let principals = ops::principals(graph).await?;
    let mut moves = Vec::new();
    for p in subject::of_session(&principals, conversation) {
        let Some(bound) = p.subject()? else { continue };
        let Some(under_key) = subject::under_key(&bound, key)? else { continue };
        if subject::bound_to(&principals, &under_key).is_empty() {
            moves.push((p.clone(), under_key));
        }
    }
    Ok(moves)
}

/// Binds each principal of `moves` to its new subject, in `trx`.
fn rebind(trx: &ProjectTransaction, moves: &[(PrincipalView, String)]) -> Result<()> {
    for (p, under_key) in moves {
        trx.edit(p)?.subject()?.set(&Some(under_key.clone()))?;
    }
    Ok(())
}
