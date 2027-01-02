//! The reason a task is on hold for, through the operations on an in-process durable node: the
//! comment a hold writes, by whom and naming what, and what leaves none; which comment gives the
//! reason where a task has several, one that is blank or one that does not read, and which where the
//! messages on every task are given together; whom a hold and a release tell; and the comment a
//! migration made of a reason, told from one someone wrote. What a hold does to its task is tested in
//! hold.rs, and the commands in crates/fwd/tests/task_hold.rs.

use ankurah::changes::ChangeSet;
use ankurah::property::{Json, PropertyAccessError, PropertyError, Ref};
use ankurah::signals::{Peek, Subscribe};
use ankurah::{Component, EntityId, LiveQuery};
use ankurah_commons::messaging::MessageView;
use anyhow::Result;
use fwd_core::hold::{self, HELD};
use fwd_core::messages::migrated::{self, MigratedMessage};
use fwd_core::messages::{self, MessageParts};
use fwd_core::model::*;
use fwd_core::ops::{self, CreateTask, MessageContext, MOVE_KEY};
use fwd_core::project_graph::{NodeGraph, ProjectGraph, ProjectGraphError};
use fwd_core::routing;
use fwd_core::rules::{RuleError, Verb};
use fwd_core::working_set::{self, Extent, Holder, Holding, RecordKind, SectionKind};
use message::ByHand;
use project::{project, project_over, Project, REASON};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

mod common;
#[path = "common/message.rs"]
mod message;
#[path = "common/project.rs"]
mod project;
#[path = "common/unreadable_message.rs"]
mod unreadable_message;

/// The migration that makes a comment of the reason a task once held.
const MIGRATION: &str = "ankurah-0.10/hold-reason";

impl Project {
    /// A task the person files, titled `title`, and assigns to the agent.
    async fn task(&self, title: &str) -> Result<EntityId> {
        let spec = CreateTask { title: title.into(), ..Default::default() };
        let task = ops::create_task(&self.graph, self.person, spec).await?;
        ops::assign(&self.graph, self.person, task, Some(self.agent)).await?;
        Ok(task)
    }

    /// The reason `task` is on hold for, as a reader is given it.
    async fn reason(&self, task: EntityId) -> Result<Option<String>> {
        Ok(hold::reason_of(&self.graph, &self.view(task).await?).await?)
    }

    /// The comments on `task`, oldest first.
    async fn comments(&self, task: EntityId) -> Result<Vec<(PlacementView, MessageParts)>> {
        ops::messages_about(&self.graph, "task", task).await
    }

    /// A comment on `task` by the person that records a hold, its text `reason`, written at `created`,
    /// as no command writes one: a hold dates its own comment, by the clock or after the task's latest
    /// hold, and refuses a blank reason.
    async fn records_a_hold(&self, task: EntityId, reason: &str, created: i64) -> Result<EntityId> {
        let trx = self.graph.begin();
        let id = trx.create(&self.comment(task, reason, created)).await?.0.id();
        trx.commit().await?;
        Ok(id)
    }

    /// Stores in the message `id`, for the task it is on, a value that names nothing, as no command does.
    async fn task_made_unreadable(&self, id: EntityId) -> Result<()> {
        let message: PlacementView = self.graph.get(id).await?;
        let trx = self.graph.begin();
        let task = trx.edit_part::<MessageRouting>(&message).await?.task()?;
        task.backend.set(task.property, Some(ankurah::Value::Bool(true)));
        trx.commit().await?;
        Ok(())
    }

    fn comment(&self, task: EntityId, reason: &str, created: i64) -> ByHand {
        let (placement, said, written, routing) = message::by_hand(self.graph.project(), self.person, created, reason);
        let context = Json::new(json!({ MOVE_KEY: HELD }));
        (placement, said, written, MessageRouting { task: Some(Ref::new(task)), context, ..routing })
    }

    /// What the agent is assigned, with the reasons of its holds or without.
    async fn assigned(&self, hold_reasons: bool) -> Result<Holding> {
        let extent =
            Extent { sections: vec![SectionKind::Assigned], ready_in: None, ready: 0, unread: 0, hold_reasons };
        let mut held = working_set::read(&self.graph, Holder::Principal(self.agent), &extent).await?;
        Ok(held.remove(0))
    }
}

/// `m`'s author, the move it names, and its text.
fn said((_, (message, written, routing)): &(PlacementView, MessageParts)) -> Result<(EntityId, Value, String)> {
    let context: Value = routing.context()?.into();
    Ok((written.by()?.id()?, context, ops::text(message.content())?))
}

/// A hold writes one comment on its task, by whoever ran it, naming the move `held`, its text the reason
/// alone, trimmed and with nothing before it, each reference in it stored as a post stores one and
/// joined to what it names; a reason that begins as another move's comment does keeps its words. It is
/// what a reader is given, whole.
#[tokio::test]
async fn a_hold_writes_one_comment_whose_text_is_the_reason_alone() -> Result<()> {
    let p = project().await?;
    let (task, other) = (p.task("Draw the panel").await?, p.task("Name the page").await?);
    let typed = format!("  Held: waits for [[{}]], says @tester\n", &other.to_base64()[..8]);
    ops::hold(&p.graph, p.agent, task, &typed).await?;
    let stored = format!("Held: waits for [[{}]], says [[{}]]", other.to_base64(), p.person.to_base64());
    let comments = p.comments(task).await?;
    let [comment] = &comments[..] else { panic!("one comment, not {}", comments.len()) };
    assert_eq!(said(comment)?, (p.agent, json!({"move": "held"}), stored.clone()));
    let mentions = ops::relations_from(&p.graph, comment.0.id(), Some(RelationKind::Mention)).await?;
    let mut named = mentions.iter().map(|r| Ok(r.to_id()?)).collect::<Result<Vec<_>>>()?;
    named.sort_by_key(|id| *id != other);
    assert_eq!(named, [other, p.person]);
    assert_eq!(p.reason(task).await?, Some(stored));
    Ok(())
}

/// A reason that is blank, one that names something that is not there, and a hold of a task that is
/// finished each leave the task and its comments exactly as they were, the first two on a task that is
/// not on hold and on one that is.
#[tokio::test]
async fn a_hold_that_is_refused_leaves_the_task_and_its_comments_as_they_were() -> Result<()> {
    let p = project().await?;
    let task = p.task("Draw the panel").await?;
    let stands = async || {
        let view = p.view(task).await?;
        let comments = p.comments(task).await?.iter().map(said).collect::<Result<Vec<_>>>()?;
        anyhow::Ok((view.status()?, view.updated()?, comments))
    };
    for _ in 0..2 {
        let before = stands().await?;
        for blank in ["", " \n "] {
            let refused = ops::hold(&p.graph, p.agent, task, blank).await.unwrap_err();
            assert_eq!(refused.downcast_ref(), Some(&RuleError::HoldWithoutReason), "{refused:#}");
        }
        let refused = ops::hold(&p.graph, p.agent, task, "waits for [[zzzzzzzz]]").await.unwrap_err();
        assert!(refused.to_string().contains("zzzzzzzz"), "{refused:#}");
        assert_eq!(stands().await?, before);
        ops::hold(&p.graph, p.agent, task, REASON).await?;
    }
    ops::transition(&p.graph, p.person, task, Verb::Done, None).await?;
    let before = stands().await?;
    assert!(ops::hold(&p.graph, p.agent, task, REASON).await.is_err());
    assert_eq!(stands().await?, before);
    Ok(())
}

/// What a remark on `task` is posted with.
fn about(task: EntityId) -> MessageContext {
    MessageContext { task_id: Some(task), ..Default::default() }
}

/// Of the comments that record a task's holds, the latest gives the reason, by when it was written, and
/// of two written in one millisecond the one with the later id, whatever order they are handed in; a
/// comment that records no hold gives none, however late.
#[tokio::test]
async fn the_latest_comment_of_a_hold_gives_the_reason_whatever_order_they_come_in() -> Result<()> {
    let p = project().await?;
    let task = p.task("Draw the panel").await?;
    p.records_a_hold(task, "the first", 10).await?;
    let mut alike = [p.records_a_hold(task, "one", 20).await?, p.records_a_hold(task, "another", 20).await?];
    alike.sort();
    let trx = p.graph.begin();
    for (context, text, at) in [(json!({ MOVE_KEY: "returned" }), "Returned: no", 30), (json!({}), "a remark", 40)] {
        let (placement, said, written, routing) = p.comment(task, text, at);
        trx.create(&(placement, said, written, MessageRouting { context: Json::new(context), ..routing })).await?;
    }
    trx.commit().await?;

    let mut comments = p.comments(task).await?;
    let later = ops::text(p.graph.get::<(PlacementView, MessageView)>(alike[1]).await?.1.content())?;
    for _ in 0..comments.len() {
        comments.rotate_left(1);
        assert_eq!(hold::reason(&comments)?, Some(later.clone()));
        comments.reverse();
        assert_eq!(hold::reason(&comments)?, Some(later.clone()));
        comments.reverse();
    }
    assert_eq!(hold::reason(&comments[..0])?, None, "no comment, no reason");
    Ok(())
}

/// A new hold's reason is the one a reader is given though an earlier hold of the task is dated after it by
/// the clock, as one written before the clock was set back is, whether the task was released between the
/// two or not. Where no hold is dated later, a hold's comment is dated by the clock.
#[tokio::test]
async fn a_new_hold_gives_the_reason_though_an_earlier_ones_comment_is_dated_later() -> Result<()> {
    let p = project().await?;
    for released in [false, true] {
        let task = p.task("Draw the panel").await?;
        let before = fwd_core::now_ms();
        ops::hold(&p.graph, p.agent, task, REASON).await?;
        let written = messages::written_at(&p.comments(task).await?[0].1 .1)?;
        assert!((before..=fwd_core::now_ms()).contains(&written), "by the clock: {written}");

        p.records_a_hold(task, "waits for the clock", fwd_core::now_ms() + 60_000).await?;
        assert_eq!(p.reason(task).await?.as_deref(), Some("waits for the clock"));
        if released {
            ops::release(&p.graph, task).await?;
        }
        ops::hold(&p.graph, p.agent, task, "waits for the review").await?;
        assert_eq!(p.reason(task).await?.as_deref(), Some("waits for the review"), "released between: {released}");
    }
    Ok(())
}

/// A task is put on hold again also where its latest hold is dated at the last time there is, after which no
/// comment can be dated.
#[tokio::test]
async fn a_hold_dated_at_the_last_time_there_is_keeps_no_one_from_putting_the_task_on_hold() -> Result<()> {
    let p = project().await?;
    let task = p.task("Draw the panel").await?;
    p.records_a_hold(task, "waits for the clock", i64::MAX).await?;
    ops::hold(&p.graph, p.agent, task, REASON).await?;
    assert_eq!(p.view(task).await?.status()?, TaskStatus::OnHold);
    let mut written = Vec::new();
    for (_, (_, created, _)) in p.comments(task).await? {
        written.push(messages::written_at(&created)?);
    }
    assert_eq!(written, [i64::MAX; 2]);
    Ok(())
}

/// Where the latest comment of a task's holds is blank the task is on hold for no reason, and an earlier
/// hold's is not given in its place: for an empty text, which its getter reads as missing, as for one of
/// spaces.
#[tokio::test]
async fn a_blank_latest_comment_gives_no_reason_and_not_an_earlier_ones() -> Result<()> {
    let p = project().await?;
    for blank in ["", " \n "] {
        let task = p.task("Draw the panel").await?;
        ops::hold(&p.graph, p.agent, task, REASON).await?;
        p.records_a_hold(task, blank, i64::MAX).await?;
        assert_eq!(p.reason(task).await?, None, "{blank:?}");
    }
    Ok(())
}

/// A task that is not on hold has no reason, whatever comments its holds left: one released, and one
/// moved on.
#[tokio::test]
async fn a_task_released_or_moved_on_has_no_reason_of_a_hold() -> Result<()> {
    let p = project().await?;
    let (released, done) = (p.task("Draw the panel").await?, p.task("Name the page").await?);
    for task in [released, done] {
        ops::hold(&p.graph, p.agent, task, REASON).await?;
        assert_eq!(p.reason(task).await?.as_deref(), Some(REASON));
    }
    ops::release(&p.graph, released).await?;
    ops::transition(&p.graph, p.person, done, Verb::Done, None).await?;
    for task in [released, done] {
        assert_eq!(p.reason(task).await?, None);
        assert_eq!(p.comments(task).await?.len(), 1, "its comment stays");
    }
    Ok(())
}

/// Of the messages of a project, each task is given the reason of its own latest hold, and none where no
/// message on it records one, whatever another task's say.
#[tokio::test]
async fn each_task_is_given_its_own_reason_from_the_messages_of_them_all() -> Result<()> {
    let p = project().await?;
    let (panel, page) = (p.task("Draw the panel").await?, p.task("Name the page").await?);
    let remarked_on = p.task("Name the panel").await?;
    p.records_a_hold(panel, "the first", 10).await?;
    p.records_a_hold(page, "waits for the review", 20).await?;
    p.records_a_hold(panel, REASON, 30).await?;
    p.records_a_hold(page, "waits for the clock", 40).await?;
    ops::post_message(&p.graph, p.agent, "a remark", MessagePriority::Next, about(remarked_on)).await?;
    let messages: Vec<(PlacementView, MessageParts)> = p.graph.all().await?;
    assert_eq!(messages.len(), 5);
    assert_eq!(hold::reason_on(panel, &messages)?.as_deref(), Some(REASON));
    assert_eq!(hold::reason_on(page, &messages)?.as_deref(), Some("waits for the clock"));
    assert_eq!(hold::reason_on(remarked_on, &messages)?, None);
    Ok(())
}

/// A message that records a hold and does not say of which task may be the latest of any task on hold, so it
/// is an error and never passed over for an earlier hold's, and so is one that does not say whether it
/// records a hold either. One that records none has no part in a reason, whatever it is on.
#[tokio::test]
async fn a_hold_recorded_of_a_task_that_does_not_read_is_an_error_and_not_an_earlier_reason() -> Result<()> {
    for says_that_it_records_a_hold in [true, false] {
        let p = project().await?;
        let task = p.task("Draw the panel").await?;
        let reason = async || Ok::<_, anyhow::Error>(hold::reason_on(task, &p.graph.all().await?));
        p.records_a_hold(task, REASON, 10).await?;
        let remark = ops::post_message(&p.graph, p.agent, "a remark", MessagePriority::Next, about(task)).await?;
        p.task_made_unreadable(remark).await?;
        assert_eq!(reason().await??.as_deref(), Some(REASON), "a remark, whatever it is on");

        let later = if says_that_it_records_a_hold {
            p.records_a_hold(task, "waits for the review", 20).await?
        } else {
            let trx = p.node.begin();
            let unreadable = unreadable_message::on_task(p.graph.project(), task, p.agent, 20, "waits for the review");
            let (placement, ..) = trx.create(&unreadable).await?;
            let id = placement.id();
            trx.commit().await?;
            id
        };
        p.task_made_unreadable(later).await?;
        let read = reason().await?;
        let of_its_task = matches!(read, Err(PropertyAccessError::Property(PropertyError::InvalidVariant { .. })));
        assert!(of_its_task, "{read:?}, where it says that it records a hold: {says_that_it_records_a_hold}");
    }
    Ok(())
}

/// A `Created` of the Commons' that says neither when nor by whom, known to a store by the id the Commons
/// minted it with.
#[derive(Component, Debug, Clone, Serialize, Deserialize)]
#[component(id = "iWrKbV6gFd3tPkoVKmFkGyR2VVuDitsSWhb32k3_MDA", no_ffi)]
struct Created {}

/// A comment of a hold whose time does not read may be the latest, so it is an error and never passed
/// over for an earlier hold's. It keeps no one from putting the task on hold again. Its text has no such
/// case: one left out reads as an empty one, which is no reason.
#[tokio::test]
async fn a_comment_of_a_hold_whose_time_does_not_read_is_an_error() -> Result<()> {
    let p = project().await?;
    let task = p.task("Draw the panel").await?;
    ops::hold(&p.graph, p.agent, task, REASON).await?;
    let (placement, said, _, routing) = message::by_hand(p.graph.project(), p.agent, 1, "waits for a name");
    let context = Json::new(json!({MOVE_KEY: HELD}));
    let routing = MessageRouting { task: Some(Ref::new(task)), context, ..routing };
    let trx = p.node.begin();
    trx.create(&(placement, said, Created {}, routing)).await?;
    trx.commit().await?;
    let refused = hold::reason_of(&p.graph, &p.view(task).await?).await.expect_err("its time does not read");
    assert!(matches!(refused, ProjectGraphError::Property(_)), "{refused:?}");
    assert_eq!(ops::hold(&p.graph, p.agent, task, REASON).await?, TaskStatus::OnHold);
    Ok(())
}

/// A comment of a hold that does not read, here one whose context does not, is an error and never no
/// reason. What the agent is assigned, read with the reasons of its holds, says that the task could not be
/// read, and lists the others; read without them, as `fwd context` reads it, it meets no comment and lists
/// the task as on hold.
#[tokio::test]
async fn a_comment_of_a_hold_that_does_not_read_is_an_error_and_its_task_is_said_to_be_unreadable() -> Result<()> {
    let p = project().await?;
    let (task, other) = (p.task("Draw the panel").await?, p.task("Name the page").await?);
    for task in [task, other] {
        ops::hold(&p.graph, p.agent, task, REASON).await?;
    }
    let trx = p.node.begin();
    trx.create(&unreadable_message::on_task(p.graph.project(), task, p.agent, 1, "waits for a name")).await?;
    trx.commit().await?;

    let refused = hold::reason_of(&p.graph, &p.view(task).await?).await.expect_err("it does not read");
    assert!(matches!(refused, ProjectGraphError::Property(_)), "{refused:?}");

    let held = p.assigned(true).await?;
    let assigned = &held.sections[0];
    assert_eq!((assigned.unreadable.clone(), assigned.total), (vec![task], 1));
    assert_eq!((assigned.records[0].id, assigned.records[0].hold_reason()), (other, Some(REASON)));
    let mut read_of = held.hold_reasons_read_of.clone();
    read_of.sort_by_key(|id| *id != task);
    assert_eq!(read_of, [task, other], "each reason was asked for, whether it read or not");

    let held = p.assigned(false).await?;
    let assigned = &held.sections[0];
    assert!(assigned.unreadable.is_empty() && held.hold_reasons_read_of.is_empty());
    assert_eq!(assigned.total, 2);
    for r in &assigned.records {
        let on_hold = RecordKind::Task { status: Some(TaskStatus::OnHold), hold_reason: None };
        assert_eq!(r.kind, on_hold);
    }
    Ok(())
}

/// What routing plans of a hold and of its release, whose delivery the daemon's service tests
/// (crates/fwd/src/services/routing.rs). A hold tells whom a comment on its task tells, by its comment: the task's
/// assignee and whomever the reason names, and never whoever ran it. The change of the task tells no one,
/// nor does a release, which writes no comment.
#[tokio::test]
async fn a_hold_tells_whom_a_comment_tells_and_a_release_tells_no_one() -> Result<()> {
    let p = project().await?;
    let ines = ops::ensure_principal(&p.graph, "ines", "Ines", PrincipalKind::Human, None).await?;
    let task = p.task("Draw the panel").await?;
    let told = async |previous: TaskStatus| -> Result<Vec<(EntityId, NotificationType)>> {
        let mut planned = Vec::new();
        for m in p.comments(task).await? {
            planned.extend(routing::plan_for_message(&p.graph, &m).await?);
        }
        planned.extend(routing::plan_for_task_status(&p.graph, &p.view(task).await?, previous, Some(p.person)).await?);
        let mut told: Vec<_> = planned.iter().map(|plan| (plan.recipient, plan.notification_type)).collect();
        told.sort_by_key(|(who, _)| *who != p.agent);
        Ok(told)
    };
    ops::hold(&p.graph, p.person, task, "waits for @ines to rule on the name, says @tester").await?;
    let by_the_hold = [(p.agent, NotificationType::TaskCommented), (ines, NotificationType::Mentioned)];
    assert_eq!(told(TaskStatus::Open).await?, by_the_hold);
    ops::release(&p.graph, task).await?;
    assert_eq!(told(TaskStatus::OnHold).await?, by_the_hold, "the release adds nothing");
    Ok(())
}

/// A comment a migration made of the reason a task once held reads as any hold's: its text as it was
/// typed, a handle and a reference to something no record is named by among it, whole and unchanged, and
/// no reader fails on either. It names the migration that made it, where one a hold wrote names none.
#[tokio::test]
async fn a_comment_a_migration_made_gives_the_reason_as_it_was_typed_and_names_the_migration() -> Result<()> {
    let p = project().await?;
    for typed in ["  waits for @tester to rule", "waits for [[the merge of 12]]"] {
        let task = p.task("Draw the panel").await?;
        ops::hold(&p.graph, p.agent, task, REASON).await?;
        let written = p.comments(task).await?.remove(0);
        let trx = p.graph.begin();
        let mark = Migrated { migration: MIGRATION.into() };
        let (placement, said, by, routing) = p.comment(task, typed, i64::MAX);
        let carried = trx.create(&(placement, said, by, routing, mark)).await?.0.id();
        trx.commit().await?;

        assert_eq!(p.reason(task).await?.as_deref(), Some(typed));
        let listed = p.assigned(true).await?;
        assert!(listed.sections[0].records.iter().any(|r| r.id == task && r.hold_reason() == Some(typed)));
        let carried: PlacementView = p.graph.get(carried).await?;
        assert_eq!(migrated::migration_of(&p.graph, &carried).await?.as_deref(), Some(MIGRATION));
        assert_eq!(migrated::migration_of(&p.graph, &written.0).await?, None);
    }
    Ok(())
}

/// The ids of the messages `query` holds, once it has its first results.
async fn held(query: &LiveQuery<MigratedMessage>) -> Result<Vec<EntityId>> {
    query.wait_initialized().await?;
    Ok(query.peek().iter().map(|(placement, _)| placement.id()).collect())
}

/// The page's standing read of the messages a migration made answers on a store that holds more records
/// than one statement takes values (`common`), where a read of every record fails: with none while no
/// message carries the mark, loading nothing else; and with one that comes to carry it, of whichever
/// project.
#[tokio::test]
async fn the_messages_a_migration_made_are_followed_on_a_store_too_large_to_read_whole() -> Result<()> {
    let (store, cap) = common::store_to_cap().await?;
    let p = project_over(store).await?;
    let elsewhere = ProjectGraph::ensure(p.node.clone(), uuid::Uuid::new_v4(), "elsewhere").await?;
    let task = p.task("Draw the panel").await?;
    let trx = p.graph.begin();
    for n in 0..common::VALUES_PER_STATEMENT + 8 {
        trx.create(&p.comment(task, "a remark", i64::from(n))).await?;
    }
    trx.commit().await?;
    cap.lower().await?;
    let all = NodeGraph::new(p.node.clone()).all::<(PlacementView, MessageParts)>().await;
    let refused = all.map(|all| all.len()).expect_err("more than one read takes");
    assert!(refused.to_string().contains("too many SQL variables"), "{refused}");

    let none_yet = p.graph.query_migrated_messages()?;
    assert_eq!(held(&none_yet).await?, []);
    let (heard, mut arrivals) = tokio::sync::mpsc::unbounded_channel();
    let _hearing = none_yet.subscribe(move |_: ChangeSet<MigratedMessage>| {
        let _ = heard.send(());
    });
    let trx = elsewhere.begin();
    let (_, said, by, routing) = p.comment(task, REASON, 1);
    let there = Placement { project: elsewhere.project() };
    let carried = trx.create(&(there, said, by, routing, Migrated { migration: MIGRATION.into() })).await?.0.id();
    trx.commit().await?;
    while held(&none_yet).await?.is_empty() {
        let arrived = tokio::time::timeout(Duration::from_secs(60), arrivals.recv()).await;
        arrived.expect("the message arrives").expect("the query stays open");
    }
    assert_eq!(held(&none_yet).await?, [carried], "it arrives in the query that stands");
    assert_eq!(held(&p.graph.query_migrated_messages()?.into()).await?, [carried], "and is in one opened after it");
    assert!(none_yet.error().value().is_none());
    Ok(())
}
