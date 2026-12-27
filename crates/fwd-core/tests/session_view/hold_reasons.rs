//! The reasons the tasks on hold are on hold for, which the view shows and follows: each is a comment
//! on its task, which arrives and is edited with no change to the task, so the view listens to the
//! comments of the tasks on hold it shows, and of no other.

use super::*;
use fwd_core::hold::HELD;

/// What the view of `s1` listens to of the comments on tasks.
async fn comments_listened_to(t: &Two) -> Result<BTreeSet<LiveRead>> {
    let reads = session_view::read(&t.alpha, "s1", Reader::Identity("tester")).await?.live_reads();
    Ok(reads.into_iter().filter(|read| matches!(read, LiveRead::CommentsOnTask(_))).collect())
}

/// The tasks among those the group `g` holds on hold, by title, each with its reason; then what the
/// group's first list says beside its rows, where a task that could not be read is counted.
async fn on_hold(t: &Two, g: usize) -> Result<(Vec<(Value, Value)>, Value)> {
    let json = view(&t.alpha, Reader::Identity("tester")).await?;
    let rows = rows(&json, g, "on_hold").iter().map(|r| (r["title"].clone(), r["hold_reason"].clone())).collect();
    Ok((rows, json["principals"][g]["sections"][0]["lines"].clone()))
}

/// The view listens to the comments on each task on hold it shows, one a retired principal left among
/// them, and on no other task: not one in progress, nor one once it is released.
#[tokio::test]
async fn the_view_listens_to_the_comments_of_the_tasks_on_hold_and_of_no_other() -> Result<()> {
    let t = two().await?;
    let parked = t.assigned("Draw the panel", false, false).await?;
    let released = t.assigned("Name the page", false, false).await?;
    t.assigned("Retry on disconnect", false, false).await?;
    let left = t.assigned("Cap the backoff", false, false).await?;
    ops::assign(&t.alpha, t.tester, left, Some(t.subagent)).await?;
    for task in [parked, released, left] {
        ops::hold(&t.alpha, t.lead, task, "waits for the merge of pull request 12").await?;
    }
    ops::retire_principal(&t.alpha, "impl-sam").await?;
    let on = |tasks: &[EntityId]| tasks.iter().map(|task| LiveRead::CommentsOnTask(*task)).collect::<BTreeSet<_>>();
    assert_eq!(comments_listened_to(&t).await?, on(&[parked, released, left]));
    ops::release(&t.alpha, released).await?;
    assert_eq!(comments_listened_to(&t).await?, on(&[parked, left]));
    Ok(())
}

/// An edit of a hold's comment wakes the view through its read of the task's comments alone, the task
/// unchanged, and the row then gives the new reason.
#[tokio::test]
async fn an_edit_of_a_holds_comment_wakes_the_view_with_no_change_to_the_task() -> Result<()> {
    let t = two().await?;
    let task = t.assigned("Draw the panel", false, false).await?;
    ops::hold(&t.alpha, t.lead, task, "waits for the merge of pull request 12").await?;
    let reads = session_view::read(&t.alpha, "s1", Reader::Identity("tester")).await?.live_reads();
    let mut following = Following::open(&t.alpha, reads.clone())?;
    for read in &reads {
        following.until(read, 1).await;
    }
    let comment = ops::messages_about(&t.alpha, "task", task).await?.remove(0).id();
    ops::edit_message(&t.alpha, t.lead, comment, "waits for the review").await?;
    assert_eq!(following.next().await, Some(LiveRead::CommentsOnTask(task)));
    assert_eq!(on_hold(&t, 0).await?.0, [(json!("Draw the panel"), json!("waits for the review"))]);
    Ok(())
}

/// A reason that names a person and a task shows both by name, in the row and in its line, and no id.
#[tokio::test]
async fn what_a_reason_names_is_shown_by_name() -> Result<()> {
    let t = two().await?;
    let task = t.assigned("Draw the panel", false, false).await?;
    let named = t.assigned("Name the page", false, false).await?;
    let reason = format!("waits for @tester to rule on [[{}]]", named.to_base64());
    ops::hold(&t.alpha, t.lead, task, &reason).await?;
    let json = view(&t.alpha, Reader::Identity("tester")).await?;
    let row = rows(&json, 0, "on_hold")[0];
    assert_eq!(row["hold_reason"], json!("waits for @tester to rule on Name the page"), "{row}");
    let line = row["lines"][0].as_str().unwrap_or_default();
    assert!(line.starts_with("On hold: waits for ") && line.contains("Name the page"), "{line}");
    Ok(())
}

/// A message that leaves out when it was written: a component of the label of
/// `fwd_core::model::MessageRouting`, so that it is read as one, with fewer properties.
mod sparse {
    use ankurah::property::{Json, Ref};
    use ankurah::Component;
    use fwd_core::model::{MessagePriority, MessageStatus, Principal, Project, Task};
    use serde::{Deserialize, Serialize};

    #[derive(Component, Debug, Clone, Serialize, Deserialize)]
    #[component(label = "message", no_ffi)]
    pub struct MessageRouting {
        pub project: Ref<Project>,
        pub author: Ref<Principal>,
        #[active_type(YrsString)]
        pub content: String,
        #[active_type(LWW)]
        pub priority: MessagePriority,
        #[active_type(LWW)]
        pub status: MessageStatus,
        pub task: Option<Ref<Task>>,
        pub context: Json,
    }
}

/// A comment of a hold that does not read sets its task among those the view says it could not read,
/// with no row, and the view listens to that task's comments all the same: once the comment reads, the
/// task alone unchanged, the view is woken and draws the row with its reason. So it is for a task a
/// retired principal left.
#[tokio::test]
async fn a_task_whose_reason_does_not_read_is_drawn_once_it_does() -> Result<()> {
    for retired in [false, true] {
        let t = two().await?;
        let task = t.assigned("Draw the panel", false, false).await?;
        ops::hold(&t.alpha, t.lead, task, "waits for the merge of pull request 12").await?;
        let trx = t.node.begin();
        let comment = trx
            .create(&sparse::MessageRouting {
                project: t.alpha.project(),
                author: Ref::new(t.lead),
                content: "waits for the review".into(),
                priority: MessagePriority::Next,
                status: MessageStatus::Active,
                task: Some(Ref::new(task)),
                context: Json::new(json!({ ops::MOVE_KEY: HELD })),
            })
            .await?
            .id();
        trx.commit().await?;
        // The lead's group is the first; once it retires, its group stands after the active ones.
        let group = if retired {
            ops::retire_principal(&t.alpha, "lead-sam").await?;
            2
        } else {
            0
        };
        assert_eq!(on_hold(&t, group).await?, (vec![], json!(["fwd could not read 1 of the tasks assigned to it."])));

        let reads = session_view::read(&t.alpha, "s1", Reader::Identity("tester")).await?.live_reads();
        let mut following = Following::open(&t.alpha, reads.clone())?;
        for read in &reads {
            following.until(read, 1).await;
        }
        let trx = t.alpha.begin();
        trx.edit(&t.alpha.get::<MessageRoutingView>(comment).await?)?.created()?.set(&i64::MAX)?;
        trx.commit().await?;
        assert_eq!(following.next().await, Some(LiveRead::CommentsOnTask(task)), "retired: {retired}");
        let row = (json!("Draw the panel"), json!("waits for the review"));
        assert_eq!(on_hold(&t, group).await?, (vec![row], json!([])), "retired: {retired}");
    }
    Ok(())
}

/// The reason a migration made a comment of is shown as it was typed, an at-sign's name and a reference
/// that names nothing among it.
#[tokio::test]
async fn the_reason_a_migration_carried_over_is_shown_as_it_was_typed() -> Result<()> {
    let t = two().await?;
    for typed in ["waits for @tester to rule", "waits for [[the merge of 12]]"] {
        let task = t.assigned("Draw the panel", false, false).await?;
        ops::hold(&t.alpha, t.lead, task, "for no reason that stands").await?;
        let trx = t.alpha.begin();
        let comment = trx.edit(&ops::messages_about(&t.alpha, "task", task).await?.remove(0))?;
        comment.content()?.replace(typed)?;
        comment.add_components(Migrated { migration: "ankurah-0.10/hold-reason".into() }).await?;
        trx.commit().await?;
        assert!(on_hold(&t, 0).await?.0.contains(&(json!("Draw the panel"), json!(typed))), "{typed}");
    }
    Ok(())
}
