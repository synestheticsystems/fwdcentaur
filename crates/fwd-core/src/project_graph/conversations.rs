//! The records of which principal session a Claude Code conversation belongs to
//! (`model::SessionConversation`), read in every project, whichever one recorded them: a session's
//! agents act in several projects, and a command run in any of them names the session by one of
//! its conversations (`crate::session_key`). Each read builds its own selection, as the reads of
//! what an agent holds do; none takes a caller's. They give undone records too, which `session_key`
//! passes over.

use super::{equals, selecting, ProjectGraph};
use crate::model::SessionConversationView;
use ankurah::ankql::ast::Predicate;
use ankurah::error::RetrievalError;
use ankurah::{LiveQuery, Value};

impl ProjectGraph {
    /// The records of the conversation `conversation`, of every project: the session it belongs
    /// to, once per command that recorded it.
    pub async fn sessions_of_conversation(
        &self,
        conversation: &str,
    ) -> Result<Vec<SessionConversationView>, RetrievalError> {
        self.ctx.fetch(selecting(equals("conversation", Value::String(conversation.to_string())))).await
    }

    /// A live query on what [`ProjectGraph::sessions_of_conversation`] reads: the record a
    /// conversation gains as the first command that carries it with its session's key records it.
    pub fn query_sessions_of_conversation(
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
        self.ctx.fetch(selecting(equals("session", Value::String(session.to_string())))).await
    }

    /// Every record of a conversation of a session, of every project: what the back-out undoes.
    pub async fn every_session_conversation(&self) -> Result<Vec<SessionConversationView>, RetrievalError> {
        self.ctx.fetch(selecting(Predicate::True)).await
    }
}
