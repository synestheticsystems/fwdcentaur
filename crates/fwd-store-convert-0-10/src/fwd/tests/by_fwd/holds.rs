//! What fwd reads of a hold that was carried over. It was a field of its task, which kept the status it had, and it is
//! a status and a comment now.

use fwd_core::hold::reason_of;
use fwd_core::messages::migrated::migration_of;
use fwd_core::messages::MessageParts;
use fwd_core::model::*;
use fwd_core::ops;
use fwd_core::project_graph::text;

use super::*;
use crate::testing::converted::{through_fwd, with_told_holds};
use crate::testing::fixture::ToldHold;

/// What the mark on the comment of a hold says.
const MARK: &str = "ankurah-0.10/hold-reason";

/// A task that was ever on hold, as fwd reads it.
#[derive(Debug, PartialEq)]
struct ReadTask {
    status: String,
    /// Why it is on hold.
    reason: Option<String>,
    /// Each comment on it, by its id: its text, and the migration that it says made it.
    comments: BTreeMap<EntityId, (String, Option<String>)>,
}

impl ReadTask {
    async fn of(converted: &Converted, task: &Id32, projects: &[ProjectGraph]) -> Self {
        let graph = project_of(converted, task, projects);
        let task: TaskView = graph.get(converted.new_id(task)).await.unwrap();
        let mut comments = BTreeMap::new();
        let on_it: Vec<(PlacementView, MessageParts)> = graph.messages_about("task", task.id()).await.unwrap();
        for (placement, (message, ..)) in on_it {
            let migration = migration_of(graph, &placement).await.unwrap();
            comments.insert(placement.id(), (text(message.content()).unwrap(), migration));
        }
        let reason = reason_of(graph, &task).await.unwrap();
        Self { status: task.status().unwrap().to_string(), reason, comments }
    }

    /// The texts of the comments that say a migration made them.
    fn marked_comments(&self) -> Vec<&str> {
        let marked = self.comments.values().filter(|(_, migration)| migration.as_deref() == Some(MARK));
        marked.map(|(text, _)| text.as_str()).collect()
    }
}

/// Each of `tasks`, by their ids in the former store of `converted`, as fwd reads it.
fn read_of(converted: &Converted, tasks: impl Iterator<Item = Id32>) -> Vec<ReadTask> {
    through_fwd(&converted.store(), |projects| async move {
        let mut read = Vec::new();
        for task in tasks {
            read.push(ReadTask::of(converted, &task, &projects).await);
        }
        read
    })
}

/// The value of `task` under the property `name` in the former store of `converted`.
fn former_value<'a>(converted: &'a Converted, task: &Id32, name: &str) -> Option<&'a OldValue> {
    let property = Own::of(&converted.old.catalog).unwrap().property("task", name).unwrap();
    converted.old.record(task).unwrap().value(&Old::EntityId(property))
}

#[test]
fn a_task_that_was_open_or_in_progress_is_on_hold_for_the_reason_it_had_and_any_other_has_the_comment_alone() {
    let (mut reasons, mut others) = (Vec::new(), 0);
    for (converted, holds) in with_told_holds() {
        let read = read_of(converted, holds.iter().map(|hold| hold.task));
        for (ToldHold { task, status, reason, .. }, read) in holds.into_iter().zip(read) {
            assert_eq!(read.marked_comments(), [&reason], "{task}");
            let could_be_worked_on = ["open", "in_progress"].contains(&status.as_str());
            if could_be_worked_on {
                assert_eq!((read.status.as_str(), read.reason.as_ref()), ("on_hold", Some(&reason)), "{task}");
                reasons.push(reason);
            } else {
                assert_eq!((read.status, read.reason), (status, None), "{task}");
                others += 1;
            }
        }
    }
    assert_eq!((reasons.len(), others), (9 + 2, 5 + 1));
    let one_that = |is_so: fn(&String) -> bool| reasons.iter().any(is_so);
    assert!(one_that(|reason| reason.starts_with("Held: ")), "one that begins as the comment on a move does");
    assert!(one_that(|reason| reason.contains("[[")), "one that names an id");
    assert!(one_that(|reason| reason.trim() != reason), "one with white space around it");
}

#[test]
fn a_message_that_someone_wrote_does_not_say_that_a_migration_made_it() {
    for (converted, holds) in with_told_holds() {
        let is_message = |record: &&Record| converted.conversion.kinds.kind(&record.id) == Some(Kind::Message);
        let someones = converted.old.records.iter().filter(is_message).map(|record| converted.new_id(&record.id));
        let someones: BTreeSet<EntityId> = someones.collect();
        let (with_the_mark, without) = through_fwd(&converted.store(), |projects| async move {
            let (mut with_the_mark, mut without) = (0, BTreeSet::new());
            for graph in &projects {
                for (placement, _) in graph.all::<(PlacementView, MessageParts)>().await.unwrap() {
                    match migration_of(graph, &placement).await.unwrap() {
                        Some(_) => with_the_mark += 1,
                        None => without.extend([placement.id()]),
                    }
                }
            }
            (with_the_mark, without)
        });
        assert!(!someones.is_empty());
        assert_eq!((with_the_mark, without), (holds.len(), someones));
    }
}

#[test]
fn a_hold_that_had_ended_and_a_reason_that_another_had_replaced_change_nothing_that_fwd_reads_of_the_task() {
    let mut statuses = Vec::new();
    for ((converted, holds), name) in with_told_holds().into_iter().zip(["migrated", "unmarked"]) {
        let past = fixture::past_holds_told_of(name);
        let read = read_of(converted, past.iter().map(|hold| hold.task));
        for (past, read) in past.iter().zip(read) {
            let standing = holds.iter().find(|hold| hold.task == past.task).map(|hold| &hold.reason);
            assert_eq!(standing.is_some(), past.replaced, "{}", past.task);
            assert_eq!(read.reason.as_ref(), standing, "{}", past.task);
            assert_eq!(read.marked_comments(), Vec::from_iter(standing), "{}", past.task);
            if !past.replaced {
                let status = former_value(converted, &past.task, "status");
                assert_eq!(Some(&OldValue::String(read.status.clone())), status, "{}", past.task);
            }
            statuses.push(read.status);
        }
    }
    assert_eq!(statuses, ["open", "done", "on_hold", "open"]);
}

#[test]
fn a_task_whose_hold_was_carried_over_is_released_or_started_as_any_other_and_keeps_the_comment() {
    for (converted, holds) in with_told_holds() {
        let in_progress = holds.iter().find(|hold| hold.status == "in_progress").unwrap();
        let is_nobodys = |hold: &&ToldHold| former_value(converted, &hold.task, "assignee").is_none();
        let nobodys = holds.iter().filter(is_nobodys).find(|hold| hold.status == "open").unwrap();
        through_fwd(&converted.store(), |projects| async move {
            for (hold, status) in [(in_progress, TaskStatus::Open), (nobodys, TaskStatus::InProgress)] {
                let (graph, task) = (project_of(converted, &hold.task, &projects), converted.new_id(&hold.task));
                let before = ReadTask::of(converted, &hold.task, &projects).await;
                assert_eq!((before.status.as_str(), before.reason.as_ref()), ("on_hold", Some(&hold.reason)));
                let moved = match status {
                    TaskStatus::Open => ops::release(graph, task).await,
                    _ => ops::start(graph, converted.new_id(&hold.author), task, None).await,
                };
                assert_eq!(moved.unwrap(), status);
                let expected = ReadTask { status: status.to_string(), reason: None, comments: before.comments };
                assert_eq!(ReadTask::of(converted, &hold.task, &projects).await, expected, "{}", hold.task);
            }
        });
    }
}
