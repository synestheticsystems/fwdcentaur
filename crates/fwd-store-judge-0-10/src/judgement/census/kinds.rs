//! The kinds of record that fwd has in the new store, and what it reads each by.

use crate::definitions::Label::{self, Commons, Own};

/// A kind of record as fwd lists them.
pub struct RecordKind {
    pub name: &'static str,
    /// The components that tell a record of the kind from every other.
    pub marks: &'static [Label],
    /// Those that a whole read of it asks for besides.
    pub besides: &'static [Label],
}

const fn of_fwd_s(name: &'static str, marks: &'static [Label]) -> RecordKind {
    RecordKind { name, marks, besides: &[] }
}

pub const PLACEMENT: Label = Own("placement");

pub const KINDS: [RecordKind; 13] = [
    RecordKind {
        name: "task",
        marks: &[Own("task")],
        besides: &[
            Commons("records.title"),
            Commons("records.description"),
            Commons("records.reason"),
            Commons("records.acceptance_criteria"),
            Commons("records.priority"),
            Commons("records.labels"),
        ],
    },
    RecordKind { name: "scope", marks: &[Own("scope")], besides: &[Commons("records.title")] },
    RecordKind { name: "decision", marks: &[Own("decision")], besides: &[Commons("records.title")] },
    // By fwd's own component alone: a message that is in no project's placement must not fall out of the mark too.
    RecordKind {
        name: "message",
        marks: &[Own("message")],
        besides: &[PLACEMENT, Commons("messaging.message"), Commons("records.created")],
    },
    of_fwd_s("relation", &[Own("relation")]),
    of_fwd_s("notification", &[Own("notification")]),
    of_fwd_s("principal", &[Own("principal")]),
    of_fwd_s("codeanchor", &[Own("codeanchor")]),
    of_fwd_s("formerid", &[Own("formerid")]),
    of_fwd_s("sessionconversation", &[Own("sessionconversation")]),
    RecordKind {
        name: "intention",
        marks: &[PLACEMENT, Commons("cognition.intention")],
        besides: &[Commons("records.title"), Commons("records.description"), Commons("records.created")],
    },
    RecordKind {
        name: "quotation",
        marks: &[PLACEMENT, Commons("text.quotation")],
        besides: &[Commons("records.created")],
    },
    RecordKind { name: "repository", marks: &[PLACEMENT, Commons("git.repository")], besides: &[] },
];

/// The kinds that `PLACEMENT` puts in their project. Every record in it is one of these.
pub const PLACED: [&str; 4] = ["intention", "quotation", "repository", "message"];

/// The kinds that fwd's daemon reads whole, over every project, before it listens.
pub const READ_AT_THE_START: [&str; 5] = ["message", "task", "relation", "decision", "principal"];

/// The properties that fwd selects messages by. Where no record ever held a value of one, no table has a column
/// for it, and the engine answers a selection that names it by loading every record of the store at once.
pub const MESSAGES_SELECTED_BY: [(Label, &str); 10] = [
    (PLACEMENT, "project"),
    (Commons("records.created"), "by"),
    (Own("message"), "status"),
    (Own("message"), "context"),
    (Own("message"), "task"),
    (Own("message"), "anchor"),
    (Own("message"), "scope"),
    (Own("message"), "decision"),
    (Commons("messaging.message"), "reply_to"),
    (Commons("messaging.message"), "thread"),
];
