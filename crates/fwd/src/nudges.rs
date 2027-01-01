//! The sentences that ask an agent to go through what its session holds, once that is more than a number
//! that `fwd_core` fixes for each kind of record. An agent reads one where its context starts over
//! (`agent_context`) and as it adds one too many, in the same words, which ask it about what it can let
//! go. Each is a request and refuses nothing; it names no record, and says of none that it should go, since
//! that is the agent's to judge.

use fwd_core::memories::ATTACHED_TO_SESSION_THRESHOLD;
use serde_json::{json, Value};

/// A sentence that asks an agent to go through the records of one kind that its session holds.
pub(crate) struct Nudge {
    /// The kind, as the section that lists its records is named.
    about: &'static str,
    /// How many of them the session holds, and the number it is past.
    held: usize,
    threshold: usize,
    pub(crate) says: String,
}

impl Nudge {
    /// The one about memories, for a session that has `held` attached; none up to the threshold. The
    /// session's own thread is asked about every one of them, and a subagent, which can let go of its own
    /// alone, about those.
    pub(crate) fn of_memories(held: usize, own_thread: bool) -> Option<Nudge> {
        let (which, listed) = match own_thread {
            true => ("each", "`fwd memory list --session` lists them all"),
            false => ("each of those attached to you", "`fwd memory list` lists yours"),
        };
        (held > ATTACHED_TO_SESSION_THRESHOLD).then(|| Nudge {
            about: "memories",
            held,
            threshold: ATTACHED_TO_SESSION_THRESHOLD,
            says: format!("This session has {held} memories attached: ask of {which} whether it is still valid and bears on the work, and let go of one that does not with `fwd memory detach --reason '<why>' <id>` ({listed})."),
        })
    }

    pub(crate) fn json(&self) -> Value {
        json!({"about": self.about, "held": self.held, "threshold": self.threshold, "says": self.says})
    }
}
