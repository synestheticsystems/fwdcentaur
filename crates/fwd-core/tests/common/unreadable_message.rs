//! A message whose context does not read, for the suites that hold what a reader says of one: it carries
//! every component every message carries, so that a read of messages finds it, and leaves a property out
//! of one. A message that lacked a whole component would be in no read at all.

use ankurah::property::Ref;
use ankurah::EntityId;
use ankurah_commons::messaging::Message;
use ankurah_commons::property::Timestamp;
use ankurah_commons::records::Created;
use fwd_core::model::{MessagePriority, MessageStatus, Placement, Project};

/// fwd's own component on a message by the label a store knows it by, `fwd_core::model::MessageRouting`'s,
/// with no context.
mod sparse {
    use ankurah::property::Ref;
    use ankurah::Component;
    use fwd_core::model::{MessagePriority, MessageStatus, Task};
    use serde::{Deserialize, Serialize};

    #[derive(Component, Debug, Clone, Serialize, Deserialize)]
    #[component(label = "message", no_ffi)]
    pub struct MessageRouting {
        #[active_type(LWW)]
        pub priority: MessagePriority,
        #[active_type(LWW)]
        pub status: MessageStatus,
        pub task: Option<Ref<Task>>,
    }
}

/// A comment on `task`, in `project`, by `author` at `at`, in milliseconds since the Unix epoch, which
/// says `text`.
pub fn on_task(
    project: Ref<Project>,
    task: EntityId,
    author: EntityId,
    at: i64,
    text: &str,
) -> (Placement, Message, Created, sparse::MessageRouting) {
    (
        Placement { project },
        Message { content: text.into(), reply_to: None, thread: None },
        Created { created: Timestamp::from_unix_millis(at), by: Ref::new(author) },
        sparse::MessageRouting {
            priority: MessagePriority::Next,
            status: MessageStatus::Active,
            task: Some(Ref::new(task)),
        },
    )
}
