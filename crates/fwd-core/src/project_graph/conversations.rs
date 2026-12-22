//! The records of which principal session a Claude Code conversation belongs to
//! (`model::SessionConversation`), read in every project, whichever one recorded them: a session's
//! agents act in several projects, and a command run in any of them names the session by one of
//! its conversations (`crate::session_key`). Each read builds its own selection, as the reads of
//! what an agent holds do; none takes a caller's. They give undone records too, which `session_key`
//! passes over.
//!
//! No read here loads the whole store, as the store's engine would for a read by conversation or by
//! session, which every stamped command makes, until the store holds a record of a conversation.
//! The engine reads a selection that names a property of a model from the model's table where the
//! table has a column for the property; where it has none, it loads every record of the store in
//! one statement and filters them itself (ankurah-storage-sqlite, `Query::prepare` and
//! `load_states`), which on a store of tens of thousands of records costs the whole store at each
//! read, and past SQLite's 32,766 values in one statement fails outright. The table, with columns
//! for `conversation` and `session`, which every record holds, comes with the first record. So
//! those reads read nothing while the node holds no record of a conversation
//! ([`ProjectGraph::holds_session_conversations`]), which a selection that names no property tells
//! without loading the store, and a reader waiting for a conversation's first record listens for
//! any record meanwhile: `LiveRead::session_of_conversation` chooses which of the two live queries
//! here a reader opens, and nothing outside the crate opens either.

use super::{equals, selecting, ProjectGraph};
use crate::model::SessionConversationView;
use ankurah::ankql::ast::{Parsed, Predicate, Selection};
use ankurah::error::RetrievalError;
use ankurah::{LiveQuery, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Whether the node is known to hold a record of a conversation of a session, shared by a graph and
/// every graph made from it ([`ProjectGraph::graph_of_project`], `graph_of`), so that the store is
/// asked only until it answers yes. A yes is kept, since a store that holds a record of a
/// conversation always will: Ankurah keeps no way to delete one, and the back-out marks a record
/// undone rather than removing it. A no is not, since any command may write the first record at
/// any moment.
#[derive(Clone, Default)]
pub(super) struct ConversationsHeld(Arc<AtomicBool>);

impl ProjectGraph {
    /// The records of the conversation `conversation`, of every project: the session it belongs
    /// to, once per command that recorded it.
    pub async fn sessions_of_conversation(
        &self,
        conversation: &str,
    ) -> Result<Vec<SessionConversationView>, RetrievalError> {
        self.session_conversations_where(equals("conversation", Value::String(conversation.to_string()))).await
    }

    /// A live query on what [`ProjectGraph::sessions_of_conversation`] reads: the record a
    /// conversation gains as the first command that carries it with its session's key records it,
    /// and that record undone. Its first results are read by the conversation's property, so it is
    /// opened only where the node holds a record of a conversation, as
    /// `LiveRead::session_of_conversation` chooses.
    pub(crate) fn query_sessions_of_conversation(
        &self,
        conversation: &str,
    ) -> Result<LiveQuery<SessionConversationView>, RetrievalError> {
        self.ctx.query(selecting(equals("conversation", Value::String(conversation.to_string()))))
    }

    /// The records of the conversations of the session whose key is `session`, of every project.
    pub async fn conversations_of_session(
        &self,
        session: &str,
    ) -> Result<Vec<SessionConversationView>, RetrievalError> {
        self.session_conversations_where(equals("session", Value::String(session.to_string()))).await
    }

    /// Every record of a conversation of a session, of every project: what the back-out undoes.
    pub async fn every_session_conversation(&self) -> Result<Vec<SessionConversationView>, RetrievalError> {
        self.ctx.fetch(selecting(Predicate::True)).await
    }

    /// A live query on every record of a conversation of a session, of every project: what a reader
    /// waiting for a conversation's first record listens to while the node holds none, as
    /// `LiveRead::session_of_conversation` chooses, whose first results are none and which changes
    /// with the first record made.
    pub(crate) fn query_every_session_conversation(
        &self,
    ) -> Result<LiveQuery<SessionConversationView>, RetrievalError> {
        self.ctx.query(selecting(Predicate::True))
    }

    /// Whether the node holds a record of a conversation of a session, in any project, undone or
    /// not: yes without asking once the store has said so (`ConversationsHeld`), and until then
    /// read by a selection that names no property, which the store's engine answers loading one
    /// record at most: at once where the model has no table, and where it has one by walking the
    /// store's index of ids to the first of the model's records.
    pub async fn holds_session_conversations(&self) -> Result<bool, RetrievalError> {
        let ConversationsHeld(known) = &self.conversations_held;
        if known.load(Ordering::Relaxed) {
            return Ok(true);
        }
        let any: Selection<Parsed> = Selection { predicate: Predicate::True, order_by: None, limit: Some(1) };
        let held = !self.ctx.fetch::<SessionConversationView>(any).await?.is_empty();
        if held {
            known.store(true, Ordering::Relaxed);
        }
        Ok(held)
    }

    /// The records of a conversation of a session `predicate` selects, of every project: none,
    /// unread, while the node holds none ([`ProjectGraph::holds_session_conversations`]).
    async fn session_conversations_where(
        &self,
        predicate: Predicate<Parsed>,
    ) -> Result<Vec<SessionConversationView>, RetrievalError> {
        if !self.holds_session_conversations().await? {
            return Ok(Vec::new());
        }
        self.ctx.fetch(selecting(predicate)).await
    }
}
