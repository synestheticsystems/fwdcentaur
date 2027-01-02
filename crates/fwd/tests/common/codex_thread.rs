//! A Codex thread that calls the daemon's MCP endpoint, for the suites that call it as one: on the endpoint itself, and
//! on a search.

// Not every suite spawns a thread, or makes metadata of its own.
#![allow(dead_code)]

use rmcp::model::RequestMetaObject;
use serde_json::{json, Value};

/// A Codex thread as the endpoint sees it: the metadata Codex attaches to each of its calls.
#[derive(Clone)]
pub struct Thread {
    pub thread: String,
    pub session: String,
    pub parent: Option<String>,
}

impl Thread {
    /// A thread no other spawned: its session is its own.
    pub fn top(id: &str) -> Thread {
        Thread { thread: id.into(), session: id.into(), parent: None }
    }

    /// A subagent `id` that `parent` spawned, in `parent`'s session.
    pub fn spawned(id: &str, parent: &Thread) -> Thread {
        Thread { thread: id.into(), session: parent.session.clone(), parent: Some(parent.thread.clone()) }
    }

    pub fn subject(&self) -> String {
        format!("codex:{}/{}", self.session, self.thread)
    }

    /// The `_meta` of a call this thread's model makes, as Codex 0.159.2 sends it.
    pub fn meta(&self) -> RequestMetaObject {
        let mut turn =
            json!({"thread_id": self.thread, "session_id": self.session, "turn_id": "turn-1", "model": "fake"});
        if let Some(parent) = &self.parent {
            turn["parent_thread_id"] = json!(parent);
            turn["subagent_kind"] = json!("thread_spawn");
        }
        meta(json!({"threadId": self.thread, "sessionId": self.session, "x-codex-turn-metadata": turn}))
    }
}

pub fn meta(v: Value) -> RequestMetaObject {
    let mut meta = RequestMetaObject::new();
    for (k, v) in v.as_object().cloned().unwrap_or_default() {
        meta.insert(k, v);
    }
    meta
}
