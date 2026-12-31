//! Setting how soon a question wants its answer, once it is asked (`question_priority::set`): who
//! may, in the project it was asked in and in one it moved to with its task, what is no question,
//! and the place the question then takes in the inbox of whoever it asks, over a store in memory.

use ankurah::{policy::DEFAULT_CONTEXT, Context, EntityId, Value};
use ankurah_commons::records::EditedView;
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;
use fwd_core::answering::{Answerer, AnswererNotKnown, PrincipalField};
use fwd_core::durable;
use fwd_core::model::*;
use fwd_core::ops::{self, CreateTask, MessageContext, Serves};
use fwd_core::project::Paths;
use fwd_core::project_graph::ProjectGraph;
use fwd_core::question_priority::{self, Refused};
use fwd_core::routing;
use fwd_core::subject::{self, Issuer};
use fwd_core::task_move::{self, Destination, MoveLock};

/// The project widgets: the person `tester`, `lead-1`, which `lead-2` succeeded, and `impl-a`.
struct Widgets {
    node: Context,
    graph: ProjectGraph,
    tester: EntityId,
    old_lead: EntityId,
    lead: EntityId,
    other: EntityId,
}

async fn widgets() -> Result<Widgets> {
    let node = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
    let ctx = node.context_async(DEFAULT_CONTEXT).await?;
    let graph = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "widgets").await?;
    let tester = ops::ensure_principal(&graph, "tester", "tester", PrincipalKind::Human, None).await?;
    let agent = |name: &'static str, role| ops::add_principal(&graph, name, Some(role), None, None, None, None);
    let old_lead = agent("lead-1", AgentRole::Lead).await?;
    let lead = agent("lead-2", AgentRole::Lead).await?;
    let other = agent("impl-a", AgentRole::Implementer).await?;
    ops::succeed_principal(&graph, "lead-1", lead).await?;
    Ok(Widgets { node: ctx, graph, tester, old_lead, lead, other })
}

/// The priority of the message `message`, one of `graph`'s project.
async fn priority_in(graph: &ProjectGraph, message: EntityId) -> Result<MessagePriority> {
    let (_, routing): (PlacementView, MessageRoutingView) = graph.get(message).await?;
    Ok(routing.priority()?)
}

impl Widgets {
    /// A message of `lead-1`'s in `context`, of the priority next, told as the daemon tells it.
    async fn told(&self, text: &str, context: MessageContext) -> Result<EntityId> {
        let id = ops::post_message(&self.graph, self.old_lead, text, MessagePriority::Next, context).await?;
        let planned = routing::plan_for_message(&self.graph, &self.graph.get(id).await?).await?;
        routing::apply(&self.graph, &planned).await?;
        Ok(id)
    }

    /// The one notification in `who`'s inbox: its priority, and whether it was read.
    async fn listed(&self, who: EntityId) -> Result<(MessagePriority, NotificationStatus)> {
        match ops::inbox(&self.graph, who, false).await?.as_slice() {
            [one] => Ok((one.priority()?, one.status()?)),
            several => panic!("one notification, not {}", several.len()),
        }
    }

    async fn asked(&self, whom: EntityId, text: &str) -> Result<EntityId> {
        self.told(text, MessageContext { to: Some(whom.to_base64()), ..Default::default() }).await
    }

    /// The agent `agent` of the Claude Code session `s1`, named `name`.
    async fn of_session(&self, name: &str, agent: &str) -> Result<EntityId> {
        let bound = Issuer::new("claude-code").agent("s1", agent)?.to_string();
        ops::add_principal(&self.graph, name, Some(AgentRole::Implementer), None, None, None, Some(&bound)).await
    }

    async fn priority(&self, message: EntityId) -> Result<MessagePriority> {
        priority_in(&self.graph, message).await
    }

    /// Why `by` may not set `message`'s priority, which stays next.
    async fn refused(&self, by: EntityId, message: EntityId) -> Result<Refused> {
        let refused =
            question_priority::set(&self.graph, by, message, MessagePriority::Now).await.expect_err("refused");
        assert_eq!(self.priority(message).await?, MessagePriority::Next, "a refusal writes nothing");
        refused.downcast::<Refused>()
    }
}

/// Whoever answers for a question sets its priority, and so does the person it asks: its asker while
/// that is at work, and the agent that succeeded it once it is not, when the asker is refused. It is no
/// edit of the question's text, which says nothing of being edited.
#[tokio::test]
async fn whoever_answers_for_a_question_and_the_person_it_asks_set_its_priority() -> Result<()> {
    let w = widgets().await?;
    let to_tester = MessageContext { to: Some(w.tester.to_base64()), ..Default::default() };
    let own = ops::post_message(&w.graph, w.other, "Which colours?", MessagePriority::Next, to_tester).await?;
    let of_a_succeeded_lead = w.asked(w.tester, "Which size of widget ships first?").await?;
    for (question, answers) in [(own, w.other), (of_a_succeeded_lead, w.lead)] {
        for (by, priority) in [(answers, MessagePriority::Later), (w.tester, MessagePriority::Next)] {
            question_priority::set(&w.graph, by, question, priority).await?;
            assert_eq!(w.priority(question).await?, priority);
        }
        let placement: PlacementView = w.graph.get(question).await?;
        assert!(w.graph.component_of::<EditedView>(&placement).await?.is_none(), "it is no edit");
    }
    let refused = w.refused(w.old_lead, of_a_succeeded_lead).await?;
    assert!(matches!(refused, Refused::NotTheirsToSet { answerer, .. } if answerer == Answerer::Successor(w.lead)));
    Ok(())
}

/// The own thread of a session lowers what a subagent of it asked once the subagent has finished, and
/// not while it is at work. Another subagent of the session is refused all the same, and told who may.
#[tokio::test]
async fn the_own_thread_lowers_what_a_finished_subagent_of_its_session_asked() -> Result<()> {
    let w = widgets().await?;
    let own_thread = w.of_session("lead-3", subject::MAIN).await?;
    let subagent = w.of_session("impl-b", "a1").await?;
    let another = w.of_session("impl-c", "a2").await?;
    let to_tester = MessageContext { to: Some(w.tester.to_base64()), ..Default::default() };
    let question = ops::post_message(&w.graph, subagent, "Which colours?", MessagePriority::Next, to_tester).await?;
    assert_eq!(
        w.refused(own_thread, question).await?.to_string(),
        "only whoever answers for a question and the person it asks set its priority: @impl-b asked this one, and it asks @tester"
    );
    ops::retire_principal(&w.graph, "impl-b").await?;
    assert_eq!(
        w.refused(another, question).await?,
        Refused::NotTheirsToSet {
            answerer: Answerer::OwnThread(own_thread),
            who_may: "only whoever answers for a question and the person it asks set its priority: @impl-b, which has finished, asked this one and @lead-3, its session's own thread, answers for it, and it asks @tester".into(),
        }
    );
    question_priority::set(&w.graph, own_thread, question, MessagePriority::Later).await?;
    assert_eq!(w.priority(question).await?, MessagePriority::Later);
    Ok(())
}

/// Where neither the asker, nor a successor of it, nor its session's own thread is at work, no agent
/// sets the question's priority, and the person it asks still does.
#[tokio::test]
async fn a_question_no_agent_at_work_answers_for_is_set_by_the_person_alone() -> Result<()> {
    let w = widgets().await?;
    let subagent = w.of_session("impl-b", "a1").await?;
    let to_tester = MessageContext { to: Some(w.tester.to_base64()), ..Default::default() };
    let question = ops::post_message(&w.graph, subagent, "Which colours?", MessagePriority::Next, to_tester).await?;
    ops::retire_principal(&w.graph, "impl-b").await?;
    for by in [subagent, w.lead] {
        assert_eq!(
            w.refused(by, question).await?,
            Refused::NotTheirsToSet {
                answerer: Answerer::NoOne,
                who_may: "only whoever answers for a question and the person it asks set its priority: @impl-b, which has finished, asked this one and no agent at work answers for it, and it asks @tester".into(),
            }
        );
    }
    question_priority::set(&w.graph, w.tester, question, MessagePriority::Later).await?;
    assert_eq!(w.priority(question).await?, MessagePriority::Later);
    Ok(())
}

/// Where the record that says who succeeded the asker does not read, who answers for the question is
/// not known: each agent is refused and told which record does not read, the successor and the asker
/// among them, and the person it asks still sets its priority.
#[tokio::test]
async fn where_who_answers_for_a_question_could_not_be_read_no_agent_sets_its_priority() -> Result<()> {
    let w = widgets().await?;
    let question = w.asked(w.tester, "Which size of widget ships first?").await?;
    let trx = w.graph.begin();
    let succeeded_by = trx.edit(&w.graph.get::<PrincipalView>(w.old_lead).await?)?.succeeded_by()?;
    // A value of another type than the field has, as no writer of fwd's leaves one.
    succeeded_by.backend.set(succeeded_by.property, Some(Value::I32(7)));
    trx.commit().await?;
    for by in [w.lead, w.old_lead, w.other] {
        let refused = w.refused(by, question).await?;
        let not_read = AnswererNotKnown::FieldNotRead { principal: w.old_lead, field: PrincipalField::SucceededBy };
        assert_eq!(refused, Refused::AnswererNotKnown(not_read));
        assert_eq!(
            refused.to_string(),
            format!(
                "who answers for this question could not be read: the record of the principal {} does not say who succeeded it (`succeeded_by`); until that is known, no agent sets its priority",
                &w.old_lead.to_base64()[..8]
            )
        );
    }
    question_priority::set(&w.graph, w.tester, question, MessagePriority::Later).await?;
    assert_eq!(w.priority(question).await?, MessagePriority::Later);
    Ok(())
}

/// Anyone else is refused, and told who may: the asker's successor, which answers for the question, and
/// the person asked. A question to an agent asks no person, and the agent it asks is refused too, as is
/// the triage agent that answers one asked of no one in particular.
#[tokio::test]
async fn anyone_else_is_refused_and_told_who_may() -> Result<()> {
    let w = widgets().await?;
    let refusal = |asks: &str| {
        Refused::NotTheirsToSet {
        answerer: Answerer::Successor(w.lead),
        who_may: format!(
            "only whoever answers for a question and the person it asks set its priority: @lead-1, whom @lead-2 succeeded, asked this one, and it asks {asks}"
        ),
    }
    };
    let question = w.asked(w.tester, "Which size of widget ships first?").await?;
    assert_eq!(w.refused(w.other, question).await?, refusal("@tester"));
    let to_an_agent = w.asked(w.other, "Can you take the small widget?").await?;
    let serves = Some(Serves::ProjectWide);
    let triage = ops::add_principal(&w.graph, "triage-1", Some(AgentRole::Triage), serves, None, None, None).await?;
    let of_no_one = MessageContext { asks_project: true, ..Default::default() };
    let of_no_one = w.told("Who paints the small widget?", of_no_one).await?;
    for (by, question) in [(w.other, to_an_agent), (w.tester, to_an_agent), (triage, of_no_one)] {
        assert_eq!(w.refused(by, question).await?, refusal("no person"));
    }
    Ok(())
}

/// Once a question has moved to another project with its task, the person it asks sets its priority
/// there, as the principal they have there, and from the project they were asked in, where the
/// notification of it stays. Another person there is refused, and so is one who has the person's
/// name where two people have it, in either project: the name no longer says who they are. An agent
/// there that has the person's name is no person, and is refused.
#[tokio::test]
async fn once_a_question_has_moved_the_person_it_asks_sets_it_from_either_project() -> Result<()> {
    let w = widgets().await?;
    let spec = CreateTask { title: "Ship the small widget".into(), ..Default::default() };
    let task = ops::create_task(&w.graph, w.tester, spec).await?;
    let about = MessageContext { to: Some(w.tester.to_base64()), task_id: Some(task), ..Default::default() };
    let question = w.told("Which size of widget ships first?", about).await?;
    let gadgets = ProjectGraph::ensure(w.node.clone(), uuid::Uuid::new_v4(), "gadgets").await?;
    let person = |name: &'static str| ops::ensure_principal(&gadgets, name, name, PrincipalKind::Human, None);
    let (tester_there, stranger) = (person("tester").await?, person("ana").await?);

    let folders = tempfile::tempdir()?;
    let paths = Paths { runtime_dir: folders.path().join("run"), data_dir: folders.path().join("data") };
    paths.ensure()?;
    let lock = MoveLock::take(&paths, || panic!("no other move holds the lock")).await?;
    let to = Destination::named(&w.graph, "gadgets", None).await?;
    task_move::place(&w.graph, &[task], to, lock).await?.make(&w.graph, w.tester, None).await?;

    question_priority::set(&gadgets, tester_there, question, MessagePriority::Later).await?;
    assert_eq!(priority_in(&gadgets, question).await?, MessagePriority::Later, "in the project the question is in now");
    question_priority::set(&w.graph, w.tester, question, MessagePriority::Now).await?;
    assert_eq!(priority_in(&gadgets, question).await?, MessagePriority::Now, "in the project they were asked in");

    let refused = |by: EntityId| {
        let gadgets = &gadgets;
        async move {
            let refused =
                question_priority::set(gadgets, by, question, MessagePriority::Next).await.expect_err("refused");
            assert_eq!(priority_in(gadgets, question).await?, MessagePriority::Now);
            refused.downcast::<Refused>()
        }
    };
    let told_who_may = Refused::NotTheirsToSet {
        answerer: Answerer::Successor(w.lead),
        who_may: "only whoever answers for a question and the person it asks set its priority: @lead-1 in widgets, whom @lead-2 in widgets succeeded, asked this one, and it asks @tester in widgets".into(),
    };
    assert_eq!(refused(stranger).await?, told_who_may);

    // Someone else takes the name `tester`, where the question was asked, then where it is.
    let renamed = |graph: ProjectGraph, who: EntityId, name: &'static str| async move {
        let trx = graph.begin();
        trx.edit(&graph.get::<PrincipalView>(who).await?)?.handle()?.set(&name.to_string())?;
        trx.commit().await?;
        anyhow::Ok(())
    };
    let other_tester = ops::ensure_principal(&w.graph, "ben", "ben", PrincipalKind::Human, None).await?;
    renamed(w.graph.clone(), other_tester, "tester").await?;
    assert_eq!(refused(tester_there).await?, told_who_may, "two have the name where it was asked");
    renamed(w.graph.clone(), other_tester, "ben").await?;
    renamed(gadgets.clone(), stranger, "tester").await?;
    for by in [tester_there, stranger] {
        assert_eq!(refused(by).await?, told_who_may, "two have the name where it is");
    }

    let agent = ops::add_principal(&gadgets, "impl-g", Some(AgentRole::Implementer), None, None, None, None).await?;
    renamed(gadgets.clone(), agent, "tester").await?;
    renamed(gadgets.clone(), tester_there, "cleo").await?;
    renamed(gadgets.clone(), stranger, "ana").await?;
    assert_eq!(refused(agent).await?, told_who_may, "an agent alone has the name where it is");
    Ok(())
}

/// A message that asks no one is no question, and its own author is refused.
#[tokio::test]
async fn a_message_that_asks_no_one_has_no_priority_to_set() -> Result<()> {
    let w = widgets().await?;
    let comment = w.told("The small widget is done.", MessageContext::default()).await?;
    assert_eq!(w.refused(w.old_lead, comment).await?, Refused::NotAQuestion { message: comment });
    Ok(())
}

/// The notification that told the person of a question takes the question's new priority, by which
/// their inbox is ordered, and nothing else of it changes: it lists as new to no one, and one they
/// have read stays read. One left behind the question is brought to it when the priority the
/// question has already is set again.
#[tokio::test]
async fn a_questions_place_in_the_inbox_follows_its_priority() -> Result<()> {
    let w = widgets().await?;
    let sizes = w.asked(w.tester, "Which size of widget ships first?").await?;
    let colours = w.asked(w.tester, "Which colours?").await?;
    let listed = || async {
        let inbox = ops::inbox(&w.graph, w.tester, false).await?;
        let of = |n: &NotificationView| -> Result<_> {
            let originator: serde_json::Value = n.originator()?.into();
            Ok((
                originator["message_id"].as_str().unwrap_or_default().to_string(),
                n.priority()?,
                n.status()?,
                n.updated()?,
            ))
        };
        inbox.iter().map(of).collect::<Result<Vec<_>>>()
    };
    let unread = |question: EntityId, priority| (question.to_base64(), priority, NotificationStatus::Unread, None);
    question_priority::set(&w.graph, w.lead, colours, MessagePriority::Now).await?;
    assert_eq!(listed().await?, [unread(colours, MessagePriority::Now), unread(sizes, MessagePriority::Next)]);

    let told = ops::inbox(&w.graph, w.tester, false).await?[0].id();
    ops::set_notification_status(&w.graph, &[told], NotificationStatus::Read).await?;
    question_priority::set(&w.graph, w.tester, colours, MessagePriority::Later).await?;
    let read = || (colours.to_base64(), MessagePriority::Later, NotificationStatus::Read, None);
    assert_eq!(listed().await?, [unread(sizes, MessagePriority::Next), read()]);

    let trx = w.graph.begin();
    trx.edit(&w.graph.get::<NotificationView>(told).await?)?.priority()?.set(&MessagePriority::Now)?;
    trx.commit().await?;
    for _ in 0..2 {
        question_priority::set(&w.graph, w.tester, colours, MessagePriority::Later).await?;
        assert_eq!(listed().await?, [unread(sizes, MessagePriority::Next), read()]);
    }
    Ok(())
}

/// A question's priority set after the daemon planned whom to tell of it, and before it told them,
/// finds no notification to bring along. The notification is made with the priority the question
/// has all the same, and not with the one it was planned with.
#[tokio::test]
async fn a_priority_set_while_the_question_is_being_told_is_the_one_the_inbox_shows() -> Result<()> {
    let w = widgets().await?;
    let to_tester = MessageContext { to: Some(w.tester.to_base64()), ..Default::default() };
    let question = ops::post_message(&w.graph, w.old_lead, "Which colours?", MessagePriority::Next, to_tester).await?;
    let planned = routing::plan_for_message(&w.graph, &w.graph.get(question).await?).await?;
    question_priority::set(&w.graph, w.lead, question, MessagePriority::Now).await?;
    routing::apply(&w.graph, &planned).await?;
    assert_eq!(w.listed(w.tester).await?, (MessagePriority::Now, NotificationStatus::Unread));
    Ok(())
}

/// Where the daemon tells of several questions at once, as when an agent comes to answer first for
/// those that waited, one whose priority cannot be read keeps no other's from its notification, and
/// the error says that the notifications were made.
#[tokio::test]
async fn a_question_whose_priority_cannot_be_read_keeps_no_other_from_its_notification() -> Result<()> {
    let w = widgets().await?;
    let to_tester = MessageContext { to: Some(w.tester.to_base64()), ..Default::default() };
    let question = ops::post_message(&w.graph, w.old_lead, "Which colours?", MessagePriority::Next, to_tester).await?;
    let planned = routing::plan_for_message(&w.graph, &w.graph.get(question).await?).await?;
    let mut unreadable = planned[0].clone();
    unreadable.recipient = w.other;
    unreadable.originator["message_id"] = w.tester.to_base64().into();
    question_priority::set(&w.graph, w.lead, question, MessagePriority::Now).await?;

    let failed = routing::apply(&w.graph, &[vec![unreadable], planned].concat()).await.expect_err("one failed");
    assert!(failed.to_string().starts_with("the notifications were made, but"), "{failed:#}");
    assert_eq!(w.listed(w.tester).await?, (MessagePriority::Now, NotificationStatus::Unread));
    assert_eq!(w.listed(w.other).await?, (MessagePriority::Next, NotificationStatus::Unread));
    Ok(())
}

/// Someone a question mentions, and does not ask, holds its priority too: the one set while the
/// daemon was telling them of it, and any set after.
#[tokio::test]
async fn whoever_a_question_only_mentions_sees_its_new_priority() -> Result<()> {
    let w = widgets().await?;
    let of_no_one = MessageContext { asks_project: true, ..Default::default() };
    let text = "Who paints the small widget, now that @impl-a is away?";
    let question = ops::post_message(&w.graph, w.old_lead, text, MessagePriority::Next, of_no_one).await?;
    let planned = routing::plan_for_message(&w.graph, &w.graph.get(question).await?).await?;
    let told: Vec<_> = planned.iter().map(|p| (p.recipient, p.notification_type)).collect();
    assert_eq!(told, [(w.other, NotificationType::Mentioned)]);
    question_priority::set(&w.graph, w.lead, question, MessagePriority::Now).await?;
    routing::apply(&w.graph, &planned).await?;
    assert_eq!(w.listed(w.other).await?, (MessagePriority::Now, NotificationStatus::Unread));
    question_priority::set(&w.graph, w.lead, question, MessagePriority::Later).await?;
    assert_eq!(w.listed(w.other).await?, (MessagePriority::Later, NotificationStatus::Unread));
    Ok(())
}

/// Only a question's priority may be set once someone is told of it, so the notification of a mention
/// in a comment keeps the priority it was made with.
#[tokio::test]
async fn a_mention_in_a_comment_keeps_the_priority_it_was_told_with() -> Result<()> {
    let w = widgets().await?;
    let text = "The small widget is painted, @impl-a.";
    let of_no_question = MessageContext::default();
    let comment = ops::post_message(&w.graph, w.old_lead, text, MessagePriority::Next, of_no_question).await?;
    let mut planned = routing::plan_for_message(&w.graph, &w.graph.get(comment).await?).await?;
    let told: Vec<_> = planned.iter().map(|p| (p.recipient, p.notification_type)).collect();
    assert_eq!(told, [(w.other, NotificationType::Mentioned)]);
    planned[0].priority = MessagePriority::Later;
    routing::apply(&w.graph, &planned).await?;
    assert_eq!(w.listed(w.other).await?, (MessagePriority::Later, NotificationStatus::Unread));
    Ok(())
}

/// A question asked of no one in particular takes its new priority to the inbox of every triage agent
/// that was told of it: the one that answers first for it, and one that was told before, left with it
/// unread and holds it still, though the question would not reach it now.
#[tokio::test]
async fn every_triage_agent_told_of_a_question_sees_its_new_priority() -> Result<()> {
    let w = widgets().await?;
    let triage =
        |name| ops::add_principal(&w.graph, name, Some(AgentRole::Triage), Some(Serves::ProjectWide), None, None, None);
    let first = triage("triage-1").await?;
    let of_no_one = MessageContext { asks_project: true, ..Default::default() };
    let question = w.told("Who paints the small widget?", of_no_one).await?;
    ops::retire_principal(&w.graph, "triage-1").await?;
    let second = triage("triage-2").await?;
    routing::apply(&w.graph, &routing::plan_for_waiting_questions(&w.graph).await?).await?;
    for priority in [MessagePriority::Now, MessagePriority::Later] {
        question_priority::set(&w.graph, w.lead, question, priority).await?;
        for told in [first, second] {
            assert_eq!(w.listed(told).await?, (priority, NotificationStatus::Unread));
        }
    }
    Ok(())
}
