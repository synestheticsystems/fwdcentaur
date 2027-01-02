//! Whether a message is in the thread that the page shows with another thing: a thread is drawn from its
//! first message, whichever of its messages is opened, and beneath what that first one is a comment on; and a
//! task draws each message about it beneath itself, whatever that answers.

use super::thread_root;
use crate::referents::Listing;
use crate::thread::{Link, Model};
use crate::{navigation, store, task_row};
use ankurah::EntityId;
use fwd_core::messages::MessageParts;
use fwd_core::model::{MessageRoutingView, PlacementView};

/// Whether `id` is a message in the thread that the page shows with `thing`: another message of the same
/// thread, a task, a ruling or a highlight that the thread's first message is a comment on, or a task that it, or
/// a message it hangs beneath, is joined to as one about it. Not while the page does not hold the messages and the
/// relations that say so; read inside a closure, which then runs again once it does.
pub fn is_in_thread_of(id: EntityId, thing: EntityId) -> bool {
    is_in_thread(id, thing, store::kind_of, store::message, |task, link| task_row::listing(task, link, None))
}

/// [`is_in_thread_of`], where `kind_of` says what an id names, `look_up` gives the message that one names, or none,
/// and `beneath_task` what a task lists beneath it through a link.
fn is_in_thread(
    id: EntityId,
    thing: EntityId,
    kind_of: impl Fn(EntityId) -> Option<Model>,
    look_up: impl Fn(EntityId) -> Option<(PlacementView, MessageParts)>,
    beneath_task: impl Fn(EntityId, Link) -> Listing<EntityId, Model, Link>,
) -> bool {
    // The kind first: a task of the project's own is found among what the page holds, where looking it up as a
    // message would ask the daemon for it. A record of another project is asked for by its id, as wherever the
    // page names one.
    let message = |id| (kind_of(id) == Some(Model::Message)).then(|| look_up(id)).flatten();
    let first_of = |id| message(id).map(|(_, (said, ..))| thread_root(&said).unwrap_or(id));
    let Some(first) = first_of(id) else { return false };
    let is_comment_on_it = || {
        let Some((_, (_, _, routing))) = message(first) else { return false };
        commented_on(&routing).contains(&Some(thing))
    };
    // Asked last: a task's list is made of every relation that joins something to it.
    let is_beneath_one_about_it = || {
        if kind_of(thing) != Some(Model::Task) {
            return false;
        }
        let about_it: Vec<_> = match beneath_task(thing, Link::Concerns) {
            Listing::Ready(about) => about.into_iter().map(|about| about.id).collect(),
            Listing::Loading | Listing::Failed { .. } => return false,
        };
        let answered = |id| message(id)?.1 .0.reply_to().ok().flatten()?.id().ok();
        about_it.contains(&id) || navigation::way_up(id, first, answered).iter().any(|up| about_it.contains(up))
    };
    is_comment_on_it() || first_of(thing) == Some(first) || is_beneath_one_about_it()
}

/// The task, the ruling and the highlight that a message is a comment on, as its routing says; each none where it
/// is on none.
fn commented_on(routing: &MessageRoutingView) -> [Option<EntityId>; 3] {
    let task = routing.task().ok().flatten().and_then(|task| task.id().ok());
    let decision = routing.decision().ok().flatten().and_then(|decision| decision.id().ok());
    let anchor = routing.anchor().ok().flatten().and_then(|anchor| anchor.id().ok());
    [task, decision, anchor]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::referents::{Child, Models};
    use crate::{anchor_row, comment_box, decision_row};
    use ankurah::policy::DEFAULT_CONTEXT;
    use ankurah::{Node, PermissiveAgent};
    use ankurah_storage_sqlite::SqliteStorageEngine;
    use fwd_core::model::{MessagePriority, PrincipalKind};
    use fwd_core::ops::{self, MessageContext};
    use fwd_core::project_graph::ProjectGraph;
    use std::cell::Cell;
    use std::collections::HashMap;
    use std::sync::Arc;

    /// What a task lists beneath it.
    type Beneath = Listing<EntityId, Model, Link>;

    /// A project in which one person writes.
    struct Talk {
        graph: ProjectGraph,
        person: EntityId,
        messages: HashMap<EntityId, (PlacementView, MessageParts)>,
        tasks: Vec<EntityId>,
        /// How often a task was asked for what it lists beneath it.
        lists_made: Cell<usize>,
    }

    impl Talk {
        async fn new() -> anyhow::Result<Talk> {
            let node =
                Node::new_durable(Arc::new(SqliteStorageEngine::open_in_memory().await?), PermissiveAgent::new());
            node.wait_ready().await?;
            let context = node.context_async(DEFAULT_CONTEXT).await?;
            let graph = ProjectGraph::ensure(context, uuid::Uuid::new_v4(), "alpha").await?;
            let person = ops::ensure_principal(&graph, "person", "Person", PrincipalKind::Human, None).await?;
            Ok(Talk { graph, person, messages: HashMap::new(), tasks: vec![], lists_made: Cell::new(0) })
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

        async fn task(&mut self, title: &str) -> anyhow::Result<EntityId> {
            let task = ops::CreateTask { title: title.into(), ..Default::default() };
            self.tasks.push(ops::create_task(&self.graph, self.person, task).await?);
            Ok(self.tasks[self.tasks.len() - 1])
        }

        /// Whether `id` is in the thread of `thing`, where a task gives `concerning` of the messages that a relation
        /// joins to it as ones about it, and nothing else is asked for any.
        fn is_in_thread(&self, id: EntityId, thing: EntityId, concerning: &Beneath) -> bool {
            let kind_of = |id| match self.messages.contains_key(&id) {
                true => Some(Model::Message),
                false => self.tasks.contains(&id).then_some(Model::Task),
            };
            let message = |id| Some(self.messages.get(&id).expect("it is looked up as a message").clone());
            let beneath_task = |task, link| {
                assert!(self.tasks.contains(&task), "{task} is no task");
                self.lists_made.set(self.lists_made.get() + 1);
                match link {
                    Link::Concerns => concerning.clone(),
                    other => Listing::refused(format!("{other:?} was asked for")),
                }
            };
            is_in_thread(id, thing, kind_of, message, beneath_task)
        }
    }

    /// A question with an answer and an answer to that, another question, and a comment with an answer on each of
    /// a task, a ruling and a highlight, each comment as the box of that sends it: each message of a thread is in the
    /// thread that is shown with any other of it, and with what its first is a comment on; none is in another
    /// thread, or in that of another task.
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
        for (on, mc, is_on) in [
            (shelves, comment_box::comment_on_task(shelves), [Some(shelves), None, None]),
            (ruling, decision_row::comment_on(ruling), [None, Some(ruling), None]),
            (highlight, anchor_row::comment_on(highlight), [None, None, Some(highlight)]),
        ] {
            let comment = talk.say(mc).await?;
            let (_, (said, _, routing)) = &talk.messages[&comment];
            assert!(commented_on(routing) == is_on && thread_root(said).is_none(), "the comment on {on}");
            threads.push(vec![on, comment, talk.answer(comment).await?]);
        }
        for (at, thread) in threads.iter().enumerate() {
            for id in thread.iter().filter(|id| talk.messages.contains_key(id)) {
                for (other_at, things) in threads.iter().enumerate() {
                    for thing in things {
                        assert_eq!(
                            talk.is_in_thread(*id, *thing, &Listing::Ready(vec![])),
                            at == other_at,
                            "message {id} and {thing}"
                        );
                    }
                }
            }
        }
        assert!(
            !talk.is_in_thread(shelves, threads[3][1], &Listing::Ready(vec![])),
            "a task is no message of a thread"
        );
        Ok(())
    }

    /// A question has two answers, and a relation joins the first to a task as one about it: the task draws that
    /// answer with what answers it, and neither the question nor its other answer. The task is asked for what such
    /// relations join to it, and none is in its thread while they are not read, or could not be.
    #[tokio::test]
    async fn a_message_about_a_task_is_in_the_tasks_thread_with_what_hangs_beneath_it() -> anyhow::Result<()> {
        let mut talk = Talk::new().await?;
        let door = talk.task("Paint the door").await?;
        let question = talk.say(MessageContext::default()).await?;
        let (about_it, other) = (talk.answer(question).await?, talk.answer(question).await?);
        let beneath_it = talk.answer(about_it).await?;
        let row = |id| Child {
            id,
            models: Models::one(Model::Message),
            link: Link::Concerns,
            label: String::new(),
            created: 0,
        };
        let related = Listing::Ready(vec![row(about_it)]);
        let unread = Listing::refused("the query was refused");
        for (id, is_in) in [(question, false), (about_it, true), (beneath_it, true), (other, false)] {
            assert_eq!(talk.is_in_thread(id, door, &related), is_in, "message {id}");
            assert!(!talk.is_in_thread(id, door, &Listing::Loading), "message {id}, not read yet");
            assert!(!talk.is_in_thread(id, door, &unread), "message {id}, not to be read");
        }
        Ok(())
    }

    /// The shelves have a comment, and the door has none: whether the comment is in the thread of the shelves, or in
    /// that of a question, is told without the list of what is about a task, and so is that a task is in no thread. Only
    /// whether it is in the door's asks the door for that, once.
    #[tokio::test]
    async fn what_is_about_a_task_is_listed_only_where_nothing_else_tells() -> anyhow::Result<()> {
        let mut talk = Talk::new().await?;
        let (shelves, door) = (talk.task("Put up the shelves").await?, talk.task("Paint the door").await?);
        let comment = talk.say(comment_box::comment_on_task(shelves)).await?;
        let question = talk.say(MessageContext::default()).await?;
        for (id, thing, is_in, lists_made) in [
            (comment, shelves, true, 0),
            (comment, question, false, 0),
            (shelves, door, false, 0),
            (comment, door, false, 1),
        ] {
            assert_eq!(talk.is_in_thread(id, thing, &Listing::Ready(vec![])), is_in, "{id} and {thing}");
            assert_eq!(talk.lists_made.replace(0), lists_made, "{id} and {thing}");
        }
        Ok(())
    }
}
