//! Whether a message is in the thread that the page shows with another thing: a thread is drawn from its
//! first message, whichever of its messages is opened, and beneath what that first one is a comment on.

use super::thread_root;
use crate::store;
use crate::thread::Model;
use ankurah::EntityId;
use fwd_core::messages::MessageParts;
use fwd_core::model::PlacementView;

/// Whether `id` is a message in the thread that the page shows with `thing`: another message of the same
/// thread, or a task, a ruling or a highlight that the thread's first message is a comment on. Not while the
/// page does not hold the messages that say so; read inside a closure, which then runs again once it does.
pub fn is_in_thread_of(id: EntityId, thing: EntityId) -> bool {
    // The kind first: a task of the project's own is found among what the page holds, where looking it up as a
    // message would ask the daemon for it. A record of another project is asked for by its id, as wherever the
    // page names one.
    let message = |id| (store::kind_of(id) == Some(Model::Message)).then(|| store::message(id)).flatten();
    joins(id, thing, message)
}

/// [`is_in_thread_of`], where `message` gives the message an id names, or none.
fn joins(id: EntityId, thing: EntityId, message: impl Fn(EntityId) -> Option<(PlacementView, MessageParts)>) -> bool {
    let first_of = |id| message(id).map(|(_, (said, ..))| thread_root(&said).unwrap_or(id));
    let Some(first) = first_of(id) else { return false };
    let is_comment_on_it = || {
        let Some((_, (_, _, routing))) = message(first) else { return false };
        let task = routing.task().ok().flatten().and_then(|task| task.id().ok());
        let decision = routing.decision().ok().flatten().and_then(|decision| decision.id().ok());
        let anchor = routing.anchor().ok().flatten().and_then(|anchor| anchor.id().ok());
        [task, decision, anchor].contains(&Some(thing))
    };
    is_comment_on_it() || first_of(thing) == Some(first)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ankurah::policy::DEFAULT_CONTEXT;
    use ankurah::{Node, PermissiveAgent};
    use ankurah_storage_sqlite::SqliteStorageEngine;
    use fwd_core::model::{MessagePriority, PrincipalKind};
    use fwd_core::ops::{self, MessageContext};
    use fwd_core::project_graph::ProjectGraph;
    use std::collections::HashMap;
    use std::sync::Arc;

    /// A question with an answer and an answer to that, another question, and a comment on a task with an
    /// answer: each message of a thread is in the thread that is shown with any other of it, and with the task
    /// where its first is a comment on one; none is in the thread of the other question or of another task.
    #[tokio::test]
    async fn a_message_is_in_the_thread_of_each_other_message_of_it_and_of_what_its_first_is_on() -> anyhow::Result<()>
    {
        let node = Node::new_durable(Arc::new(SqliteStorageEngine::open_in_memory().await?), PermissiveAgent::new());
        node.wait_ready().await?;
        let context = node.context_async(DEFAULT_CONTEXT).await?;
        let graph = &ProjectGraph::ensure(context, uuid::Uuid::new_v4(), "alpha").await?;
        let person = ops::ensure_principal(graph, "person", "Person", PrincipalKind::Human, None).await?;
        let say = async |reply_to, task_id| {
            let mc = MessageContext { reply_to, task_id, ..Default::default() };
            ops::post_message(graph, person, "The top one.", MessagePriority::Next, mc).await
        };
        let task = async |title: &str| {
            let task = ops::CreateTask { title: title.into(), ..Default::default() };
            ops::create_task(graph, person, task).await
        };
        let (shelves, door) = (task("Put up the shelves").await?, task("Paint the door").await?);
        let question = say(None, None).await?;
        let answer = say(Some(question), None).await?;
        let answer_to_it = say(Some(answer), None).await?;
        let other = say(None, None).await?;
        let comment = say(None, Some(shelves)).await?;
        let on_comment = say(Some(comment), None).await?;

        let mut messages = HashMap::new();
        for id in [question, answer, answer_to_it, other, comment, on_comment] {
            messages.insert(id, graph.get::<(PlacementView, MessageParts)>(id).await?);
        }
        let in_thread_of = |id, thing| joins(id, thing, |id| messages.get(&id).cloned());
        let threads =
            [vec![question, answer, answer_to_it], vec![other], vec![shelves, comment, on_comment], vec![door]];
        for (at, thread) in threads.iter().enumerate() {
            for id in thread.iter().filter(|id| messages.contains_key(id)) {
                for (other_at, things) in threads.iter().enumerate() {
                    for thing in things {
                        assert_eq!(in_thread_of(*id, *thing), at == other_at, "message {id} and {thing}");
                    }
                }
            }
        }
        assert!(!in_thread_of(shelves, comment), "a task is no message of a thread");
        Ok(())
    }
}
