//! The caller of a hosted endpoint: an assistant, the agent of a person's chat app, which works in the
//! projects of the person who signed in with it. It is an agent with a principal of its own, as a Codex thread
//! is, in each of them that it has written in: its first write there makes it, and no read does. So what it writes
//! is its own and not the person's, and what it holds, its memories among it, is there in its next chat.
//!
//! This is the recognizer that owns the issuers of such clients, as `crate::codex` owns that of Codex's
//! threads. An assistant comes through no door but the endpoint, so it stands beside the other caller.

use super::person::Person;
use anyhow::Result;
use fwd_core::subject::{Agent, Issuer};

/// The issuer of the subjects of ChatGPT's assistants (`fwd_core::subject`). It stands in every record of who
/// such an agent is, so that under another word the same assistant would be another agent, without what it
/// holds: it is a constant, and no setting of a server's.
pub static CHATGPT: Issuer = Issuer::new("chatgpt");

/// An assistant that calls a hosted endpoint for the person who signed in with its client.
///
/// A token names a person and a client, and nothing a server vouches for tells one chat of theirs from
/// another yet. So one agent is every chat of one person's through one client, the own thread of one session
/// whose key is the person's record. What the client says of itself, in a call's `_meta` or its arguments, is
/// no part of who it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assistant {
    agent: Agent,
    person: Person,
}

impl Assistant {
    /// The assistant `person` signed in with, through the client whose issuer is `client`, both as the token
    /// the endpoint checked names them. Refused where the id of the person's record is none a subject takes
    /// (`Issuer::agent`).
    pub fn signed_in(client: &Issuer, person: Person) -> Result<Assistant> {
        Ok(Assistant { agent: client.agent(&person.id, &person.id)?, person })
    }

    pub fn agent(&self) -> &Agent {
        &self.agent
    }

    /// The person it acts for.
    pub fn person(&self) -> &Person {
        &self.person
    }
}

#[cfg(test)]
mod tests;
