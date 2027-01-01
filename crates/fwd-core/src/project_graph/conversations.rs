//! The records of which principal session a Claude Code conversation belongs to
//! (`model::SessionConversation`), read in every project, whichever one recorded them: a session's
//! agents act in several projects, and a command run in any of them names the session by one of
//! its conversations (`crate::session_key`). Each read builds its own selection, as the reads of
//! what an agent holds do; none takes a caller's.
//!
//! No read here loads the whole store, as the store's engine would for a read by conversation or by
//! session, which every stamped command makes, until the store holds a record of a conversation
//! (`held`). So those reads read nothing while the node holds none
//! ([`ProjectGraph::holds_session_conversations`]), and a reader waiting for a conversation's first
//! record listens for any record meanwhile: `LiveRead::session_of_conversation` chooses which of the
//! two live queries here a reader opens, and nothing outside the crate opens either.

use super::selections::equals;
use super::ProjectGraph;
use crate::model::{SessionConversation, SessionConversationView};
use crate::query::selecting;
use ankurah::ankql::ast::{Parsed, Predicate};
use ankurah::error::RetrievalError;
use ankurah::{LiveQuery, Value};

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
    /// conversation gains as the first command that carries it with its session's key
    /// records it, and a later one that gives it to another session. Its first results
    /// are read by the conversation's property, so it is opened only where the node holds a
    /// record of a conversation, as `LiveRead::session_of_conversation` chooses.
    pub(crate) fn query_sessions_of_conversation(
        &self,
        conversation: &str,
    ) -> Result<LiveQuery<SessionConversationView>, RetrievalError> {
        self.ctx
            .query::<SessionConversation>(selecting(equals("conversation", Value::String(conversation.to_string()))))
    }

    /// The records of the conversations of the session whose key is `session`, of every project.
    pub async fn conversations_of_session(
        &self,
        session: &str,
    ) -> Result<Vec<SessionConversationView>, RetrievalError> {
        self.session_conversations_where(equals("session", Value::String(session.to_string()))).await
    }

    /// A live query on every record of a conversation of a session, of every project: what a reader
    /// waiting for a conversation's first record listens to while the node holds none, as
    /// `LiveRead::session_of_conversation` chooses, whose first results are none and which changes
    /// with the first record made.
    pub(crate) fn query_every_session_conversation(
        &self,
    ) -> Result<LiveQuery<SessionConversationView>, RetrievalError> {
        self.ctx.query::<SessionConversation>(selecting(Predicate::True))
    }

    /// Whether the node holds a record of a conversation of a session, in any project, which any
    /// command may write the first of: asked of the store until it has said yes (`held`).
    pub async fn holds_session_conversations(&self) -> Result<bool, RetrievalError> {
        self.conversations_held.ask::<SessionConversation>(&self.ctx).await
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
        self.ctx.fetch::<SessionConversation>(selecting(predicate)).await
    }
}
