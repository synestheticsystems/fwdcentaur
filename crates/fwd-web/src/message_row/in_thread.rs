//! Whether a message is in the thread that the page shows with another thing: a thread is drawn from its
//! first message, whichever of its messages is opened, and beneath what that first one is a comment on; and a
//! task draws each message about it beneath itself, whatever that answers.

use super::thread_root;
use crate::referents::Listing;
use crate::thread::{Link, Model};
use crate::{navigation, store, task_row};
use ankurah::EntityId;
use fwd_core::messages::MessageParts;
use fwd_core::model::PlacementView;

/// Whether `id` is a message in the thread that the page shows with `thing`: another message of the same
/// thread, a task, a ruling or a highlight that the thread's first message is a comment on, or a task that it, or
/// a message it hangs beneath, is joined to as one about it. Not while the page does not hold the messages and the
/// relations that say so; read inside a closure, which then runs again once it does.
pub fn is_in_thread_of(id: EntityId, thing: EntityId) -> bool {
    // The kind first: a task of the project's own is found among what the page holds, where looking it up as a
    // message would ask the daemon for it. A record of another project is asked for by its id, as wherever the
    // page names one.
    let message = |id| (store::kind_of(id) == Some(Model::Message)).then(|| store::message(id)).flatten();
    let is_task = store::kind_of(thing) == Some(Model::Task);
    let about_it: Vec<_> = match is_task.then(|| task_row::listing(thing, Link::Concerns, None)) {
        Some(Listing::Ready(about)) => about.into_iter().map(|about| about.id).collect(),
        Some(Listing::Loading | Listing::Failed { .. }) | None => Vec::new(),
    };
    is_in_thread(id, thing, message, &about_it)
}

/// [`is_in_thread_of`], where `message` gives the message an id names, or none, and `about_it` are the messages
/// joined to `thing` as ones about it.
fn is_in_thread(
    id: EntityId,
    thing: EntityId,
    message: impl Fn(EntityId) -> Option<(PlacementView, MessageParts)>,
    about_it: &[EntityId],
) -> bool {
    let first_of = |id| message(id).map(|(_, (said, ..))| thread_root(&said).unwrap_or(id));
    let Some(first) = first_of(id) else { return false };
    let is_comment_on_it = || {
        let Some((_, (_, _, routing))) = message(first) else { return false };
        let task = routing.task().ok().flatten().and_then(|task| task.id().ok());
        let decision = routing.decision().ok().flatten().and_then(|decision| decision.id().ok());
        let anchor = routing.anchor().ok().flatten().and_then(|anchor| anchor.id().ok());
        [task, decision, anchor].contains(&Some(thing))
    };
    let is_beneath_one_about_it = || {
        let answered = |id| message(id)?.1 .0.reply_to().ok().flatten()?.id().ok();
        about_it.contains(&id) || navigation::way_up(id, first, answered).iter().any(|up| about_it.contains(up))
    };
    is_comment_on_it() || first_of(thing) == Some(first) || is_beneath_one_about_it()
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

    /// A project in which one person writes.
    struct Talk {
        graph: ProjectGraph,
        person: EntityId,
        messages: HashMap<EntityId, (PlacementView, MessageParts)>,
    }

    impl Talk {
        async fn new() -> anyhow::Result<Talk> {
            let node =
                Node::new_durable(Arc::new(SqliteStorageEngine::open_in_memory().await?), PermissiveAgent::new());
            node.wait_ready().await?;
            let context = node.context_async(DEFAULT_CONTEXT).await?;
            let graph = ProjectGraph::ensure(context, uuid::Uuid::new_v4(), "alpha").await?;
            let person = ops::ensure_principal(&graph, "person", "Person", PrincipalKind::Human, None).await?;
            Ok(Talk { graph, person, messages: HashMap::new() })
        }

        /// Writes a message that `mc` says what it answers or is on.
        async fn say(&mut self, mc: MessageContext) -> anyhow::Result<EntityId> {
            let id = ops::post_message(&self.graph, self.person, "The top one.", MessagePriority::Next, mc).await?;
            self.messages.insert(id, self.graph.get(id).await?);
            Ok(id)
        }

        async fn answer(&mut self, to: EntityId) -> anyhow::Result<EntityId> {
            self.say(MessageContext { reply_to: Some(to), ..Default::default() }).await
        }

        async fn task(&self, title: &str) -> anyhow::Result<EntityId> {
            let task = ops::CreateTask { title: title.into(), ..Default::default() };
            ops::create_task(&self.graph, self.person, task).await
        }

        fn is_in_thread(&self, id: EntityId, thing: EntityId, about_it: &[EntityId]) -> bool {
            is_in_thread(id, thing, |id| self.messages.get(&id).cloned(), about_it)
        }
    }

    /// A question with an answer and an answer to that, another question, and a comment with an answer on each of
    /// a task, a ruling and a highlight: each message of a thread is in the thread that is shown with any other of
    /// it, and with what its first is a comment on; none is in another thread, or in that of another task.
    #[tokio::test]
    async fn a_message_is_in_the_thread_of_each_other_message_of_it_and_of_what_its_first_is_on() -> anyhow::Result<()>
    {
        let mut talk = Talk::new().await?;
        let (shelves, door) = (talk.task("Put up the shelves").await?, talk.task("Paint the door").await?);
        let ruling = ops::CreateDecision {
            title: "Oak".into(),
            context: "They bend.".into(),
            decision: "Every shelf is of oak.".into(),
            consequences: "They hold.".into(),
            ..Default::default()
        };
        let ruling = ops::create_decision(&talk.graph, talk.person, ruling).await?;
        let highlight = EntityId::from_bytes([1; 32]);
        let question = talk.say(MessageContext::default()).await?;
        let answer = talk.answer(question).await?;
        let mut threads = vec![vec![question, answer, talk.answer(answer).await?], vec![door]];
        threads.push(vec![talk.say(MessageContext::default()).await?]);
        for (on, mc) in [
            (shelves, MessageContext { task_id: Some(shelves), ..Default::default() }),
            (ruling, MessageContext { decision_id: Some(ruling), ..Default::default() }),
            (highlight, MessageContext { anchor_id: Some(highlight), ..Default::default() }),
        ] {
            let comment = talk.say(mc).await?;
            threads.push(vec![on, comment, talk.answer(comment).await?]);
        }
        for (at, thread) in threads.iter().enumerate() {
            for id in thread.iter().filter(|id| talk.messages.contains_key(id)) {
                for (other_at, things) in threads.iter().enumerate() {
                    for thing in things {
                        assert_eq!(talk.is_in_thread(*id, *thing, &[]), at == other_at, "message {id} and {thing}");
                    }
                }
            }
        }
        assert!(!talk.is_in_thread(shelves, threads[3][1], &[]), "a task is no message of a thread");
        Ok(())
    }

    /// A question has two answers, and a relation joins the first to a task as one about it: the task draws that
    /// answer with what answers it, and neither the question nor its other answer.
    #[tokio::test]
    async fn a_message_about_a_task_is_in_the_tasks_thread_with_what_hangs_beneath_it() -> anyhow::Result<()> {
        let mut talk = Talk::new().await?;
        let door = talk.task("Paint the door").await?;
        let question = talk.say(MessageContext::default()).await?;
        let (about_it, other) = (talk.answer(question).await?, talk.answer(question).await?);
        let beneath_it = talk.answer(about_it).await?;
        for (id, is_in) in [(question, false), (about_it, true), (beneath_it, true), (other, false)] {
            assert_eq!(talk.is_in_thread(id, door, &[about_it]), is_in, "message {id}");
        }
        Ok(())
    }
}
