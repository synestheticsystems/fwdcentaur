//! A message written out by hand, for the suites that need one no command writes: a time of their own,
//! a blank text, a context fwd would refuse, or a component beside those every message carries.

use ankurah::property::{Json, Ref};
use ankurah::EntityId;
use ankurah_commons::messaging::Message;
use ankurah_commons::property::Timestamp;
use ankurah_commons::records::Created;
use fwd_core::model::{MessagePriority, MessageRouting, MessageStatus, Placement, Project};
use serde_json::json;

/// What one creation makes a message of: each component every message carries, so that a read of
/// messages finds it.
pub type ByHand = (Placement, Message, Created, MessageRouting);

/// A message of `project`'s by `author` at `at`, in milliseconds since the Unix epoch, which says `text`,
/// answers nothing, is about nothing and asks no one.
pub fn by_hand(project: Ref<Project>, author: EntityId, at: i64, text: &str) -> ByHand {
    (
        Placement { project },
        Message { content: text.into(), reply_to: None, thread: None },
        Created { created: Timestamp::from_unix_millis(at), by: Ref::new(author) },
        MessageRouting {
            priority: MessagePriority::Next,
            status: MessageStatus::Active,
            task: None,
            anchor: None,
            scope: None,
            decision: None,
            context: Json::new(json!({})),
            resolved_by: None,
            resolved: None,
            edited: None,
            edited_by: None,
        },
    )
}
