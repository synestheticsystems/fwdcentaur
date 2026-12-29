//! A hold as fwd writes it in a converted store, beside those that the conversion wrote.

use std::fmt::Debug;
use std::future::Future;
use std::path::{Path, PathBuf};

use ankurah::core::storage::StorageEngine;
use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::Ref;
use ankurah_commons::property::Timestamp;
use ankurah_storage_sqlite::SqliteStorageEngine;
use fwd_core::durable;
use fwd_core::hold;
use fwd_core::model::*;
use fwd_core::project_graph::{NodeGraph, ProjectGraph};

use super::*;
use crate::testing::converted::on_a_copy;

/// The task of the fixture that has nothing but its title. It is open, and no hold was ever on it.
fn never_held() -> &'static Id32 {
    let own = Own::of(&FIXTURE.old.catalog).unwrap();
    let [title, hold] = ["title", "hold"].map(|name| OldProperty::EntityId(own.property("task", name).unwrap()));
    let is_it = |record: &&Record| record.value(&title) == Some(&Old::String("Sweep the pier".into()));
    let task = FIXTURE.old.records.iter().find(is_it).unwrap();
    assert!(!task.writes.iter().any(|write| write.property == hold && write.value.is_some()), "it was on hold");
    &task.id
}

/// What `look` gives of a copy of the converted fixture, at the path that it is given, and of the graph there of
/// the project that `task` is in.
fn in_the_project_of<T, F: Future<Output = T>>(task: &Id32, look: impl FnOnce(PathBuf, ProjectGraph) -> F) -> T {
    let project = project_of(&FIXTURE, task);
    on_a_copy(&FIXTURE.store(), |copy| async move {
        let node = durable::open(SqliteStorageEngine::open(&copy).await.unwrap()).await.unwrap();
        let projects = NodeGraph::new(node.context_async(DEFAULT_CONTEXT).await.unwrap()).projects().await.unwrap();
        look(copy, projects.into_iter().find(|graph| graph.record() == project).unwrap()).await
    })
}

async fn a_principal_of(graph: &ProjectGraph) -> EntityId {
    graph.all::<PrincipalView>().await.unwrap()[0].id()
}

async fn events_of(store: &Path, record: EntityId) -> Vec<Event> {
    let events = SqliteStorageEngine::open(store).await.unwrap().dump_entity_events(record).await.unwrap();
    events.into_iter().map(|event| event.payload).collect()
}

async fn comments_on(task: EntityId, graph: &ProjectGraph) -> Vec<EntityId> {
    let comments = graph.messages_about::<(PlacementView, MessageRoutingView)>("task", task).await.unwrap();
    comments.iter().map(|(placement, _)| placement.id()).collect()
}

/// The one of `after` that is not in `before`.
fn new_one<T: PartialEq + Debug>(before: &[T], mut after: Vec<T>) -> T {
    after.retain(|one| !before.contains(one));
    let [new]: [T; 1] = after.try_into().unwrap();
    new
}

/// What fwd wrote where it put a task on hold: the task's event, and the one of the comment that says why.
fn held_by_fwd() -> (Event, Event) {
    let old = never_held();
    let task = FIXTURE.new_id(old);
    in_the_project_of(old, |store, graph| async move {
        let (events, comments) = (events_of(&store, task).await, comments_on(task, &graph).await);
        hold::hold(&graph, a_principal_of(&graph).await, task, "Wait for the bell.").await.unwrap();
        let comment = new_one(&comments, comments_on(task, &graph).await);
        (new_one(&events, events_of(&store, task).await), new_one(&[], events_of(&store, comment).await))
    })
}

/// The last-writer-wins values that `event` writes.
fn values(event: &Event) -> BTreeMap<PropertyId, Option<Value>> {
    event.operations().backend_operations("lww").flat_map(entries_of).collect()
}

/// fwd's sets `updated` beside it. The converter's does not, since no one changed the task.
#[test]
fn a_task_gets_the_status_that_fwds_own_hold_writes_and_that_alone() {
    let (of_the_task, _) = held_by_fwd();
    let mut by_fwd = values(&of_the_task);
    let updated = by_fwd.remove(&FIXTURE.own_property("task", "updated"));
    assert!(matches!(updated, Some(Some(Value::I64(_)))), "{updated:?}");
    assert_eq!(by_fwd.keys().collect::<Vec<_>>(), [&FIXTURE.own_property("task", "status")]);
    for (task, event) in &FIXTURE.conversion.added.on_carried {
        assert_eq!(values(event), by_fwd, "{task}");
    }
}

/// fwd looks for the reason of a hold by the word in a comment's context, so the word has to be its own.
#[test]
fn the_comment_of_a_hold_is_as_the_one_that_fwds_own_hold_writes_but_for_the_mark() {
    let (_, by_fwd) = held_by_fwd();
    let same_in_every_hold = |comment: &Event| {
        let values = values(comment);
        ["priority", "status", "context"].map(|name| values[&FIXTURE.own_property("message", name)].clone().unwrap())
    };
    for comment in &FIXTURE.conversion.added.in_order {
        assert_form_of_a_message_but_for_the_mark(comment, &by_fwd);
        assert_eq!(same_in_every_hold(comment), same_in_every_hold(&by_fwd));
    }
}

/// fwd reads the mark through its struct and writes none, so one is made here through the structs.
#[test]
fn the_comment_of_a_hold_has_the_form_of_one_written_through_fwds_structs_with_the_mark() {
    let old = never_held();
    let task = FIXTURE.new_id(old);
    let by_fwd = in_the_project_of(old, |store, graph| async move {
        let comment = (
            Placement { project: graph.project() },
            Message { content: "Wait for the bell.".into(), reply_to: None, thread: None },
            Created { created: Timestamp::from_unix_millis(7), by: Ref::new(a_principal_of(&graph).await) },
            MessageRouting {
                priority: MessagePriority::Next,
                status: MessageStatus::Active,
                task: Some(Ref::new(task)),
                anchor: None,
                scope: None,
                decision: None,
                context: json!({}).into(),
            },
            Migrated { migration: "of a test".into() },
        );
        let transaction = graph.begin();
        let (made, ..) = transaction.create(&comment).await.unwrap();
        let made = made.id();
        transaction.commit().await.unwrap();
        new_one(&[], events_of(&store, made).await)
    });
    for comment in &FIXTURE.conversion.added.in_order {
        assert_eq!(form(comment), form(&by_fwd));
    }
}
