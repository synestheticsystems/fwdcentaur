//! A task on hold, through the operations on an in-process durable node (D281, "A task on hold has
//! the status on hold: it is in progress nowhere"): which tasks are put on hold, what ends a hold
//! and what a hold leaves of a task's readiness. The rules are tested beside them (src/rules.rs),
//! and the commands in crates/fwd/tests/task_hold.rs.

use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::EntityId;
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;
use fwd_core::durable;
use fwd_core::model::*;
use fwd_core::ops::{self, CreateTask};
use fwd_core::project_graph::ProjectGraph;
use fwd_core::rules::{NotReadyReason, Readiness, RuleError, Verb};
use std::time::Duration;

/// Why the tasks here are put on hold.
const REASON: &str = "waits for the merge of pull request 12";

/// A project alone in a store in memory, with the person who files its tasks and moves them, and
/// the agent that starts them.
struct Project {
    graph: ProjectGraph,
    person: EntityId,
    agent: EntityId,
}

async fn project() -> Result<Project> {
    let node = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
    let ctx = node.context_async(DEFAULT_CONTEXT).await?;
    let graph = ProjectGraph::ensure(ctx, uuid::Uuid::new_v4(), "test").await?;
    let person = ops::ensure_principal(&graph, "tester", "Tester", PrincipalKind::Human, None).await?;
    let agent =
        ops::ensure_principal(&graph, "impl-sam", "Sam", PrincipalKind::Agent, Some(AgentRole::Implementer)).await?;
    Ok(Project { graph, person, agent })
}

impl Project {
    /// A task the person filed, brought to `status` by the moves that lead there: the agent starts
    /// it and submits it, and the person makes every other move. One that is to be in review needs
    /// review.
    async fn task(&self, status: TaskStatus, needs_review: bool) -> Result<EntityId> {
        let propose = matches!(status, TaskStatus::Proposed | TaskStatus::Rejected);
        let spec = CreateTask { title: format!("To be {status}"), propose, needs_review, ..Default::default() };
        let task = ops::create_task(&self.graph, self.person, spec).await?;
        match status {
            TaskStatus::Proposed | TaskStatus::Open => {}
            TaskStatus::InProgress => ops::start(&self.graph, self.agent, task, None).await?,
            TaskStatus::InReview => {
                ops::start(&self.graph, self.agent, task, None).await?;
                self.moved(task, self.agent, Verb::Submit).await?;
            }
            TaskStatus::Done if needs_review => {
                ops::start(&self.graph, self.agent, task, None).await?;
                self.moved(task, self.agent, Verb::Submit).await?;
                self.moved(task, self.person, Verb::Accept).await?;
            }
            TaskStatus::Done => drop(self.moved(task, self.person, Verb::Done).await?),
            TaskStatus::Cancelled => drop(self.moved(task, self.person, Verb::Cancel).await?),
            TaskStatus::Rejected => drop(self.moved(task, self.person, Verb::Reject).await?),
        }
        assert_eq!(self.stored(task).await?, (status, None));
        Ok(task)
    }

    /// Moves `task` by `verb` as `by`, with the note the moves that want one are refused without:
    /// the status the move leads to.
    async fn moved(&self, task: EntityId, by: EntityId, verb: Verb) -> Result<TaskStatus> {
        ops::transition(&self.graph, by, task, verb, Some("as the test moves it")).await
    }

    async fn view(&self, task: EntityId) -> Result<TaskView> {
        Ok(self.graph.get(task).await?)
    }

    /// What `task` stores: its status and its hold.
    async fn stored(&self, task: EntityId) -> Result<(TaskStatus, Option<String>)> {
        let view = self.view(task).await?;
        Ok((view.status()?, view.hold()?))
    }

    /// Writes a hold on `task` whatever its status, as a build from before D281 did, which checked
    /// nothing.
    async fn held_unchecked(&self, task: EntityId) -> Result<()> {
        let view = self.view(task).await?;
        let trx = self.graph.begin();
        trx.edit(&view)?.hold()?.set(&Some(REASON.to_string()))?;
        trx.commit().await?;
        Ok(())
    }
}

/// The statuses a hold applies to no task of.
const NEITHER_OPEN_NOR_IN_PROGRESS: [TaskStatus; 5] =
    [TaskStatus::Proposed, TaskStatus::InReview, TaskStatus::Done, TaskStatus::Cancelled, TaskStatus::Rejected];

/// A hold parks work someone could otherwise start or go on with: an open task and one in progress
/// are put on hold and keep the status they store, and a task of any other status is refused,
/// saying what its status is, and stays as it was.
#[tokio::test]
async fn only_an_open_task_or_one_in_progress_is_put_on_hold() -> Result<()> {
    let p = project().await?;
    for status in [TaskStatus::Open, TaskStatus::InProgress] {
        let task = p.task(status, false).await?;
        ops::hold(&p.graph, task, REASON).await?;
        assert_eq!(p.stored(task).await?, (status, Some(REASON.to_string())), "what it stores of its status stays");
    }
    for status in NEITHER_OPEN_NOR_IN_PROGRESS {
        let task = p.task(status, status == TaskStatus::InReview).await?;
        let refused = ops::hold(&p.graph, task, REASON).await.unwrap_err();
        assert_eq!(refused.downcast_ref(), Some(&RuleError::NeitherOpenNorInProgress { status }), "{refused:#}");
        assert_eq!(p.stored(task).await?, (status, None), "a task that is {status} stays as it was");
    }
    Ok(())
}

/// A task on hold is not ready, for its hold, as before D281; and a release ends the hold and
/// leaves what the task stores of its status, so that the task is again what it was: one put on
/// hold while in progress is in progress again, with its assignee, and one put on hold while open
/// is ready again. A release of a task that has no hold writes nothing.
#[tokio::test]
async fn a_release_returns_a_task_to_what_it_was_before_the_hold() -> Result<()> {
    let p = project().await?;
    let held = |status: TaskStatus| {
        let mut reasons = vec![NotReadyReason::Held(REASON.to_string())];
        if status != TaskStatus::Open {
            reasons.insert(0, NotReadyReason::Status(status));
        }
        Readiness::NotReady(reasons)
    };

    let started = p.task(TaskStatus::InProgress, false).await?;
    ops::hold(&p.graph, started, REASON).await?;
    assert_eq!(ops::readiness(&p.graph, &p.view(started).await?).await?, held(TaskStatus::InProgress));
    ops::release(&p.graph, started).await?;
    assert_eq!(p.stored(started).await?, (TaskStatus::InProgress, None));
    assert_eq!(ops::assignee_of(&p.view(started).await?)?, Some(p.agent), "its assignee stays");

    let open = p.task(TaskStatus::Open, false).await?;
    ops::hold(&p.graph, open, REASON).await?;
    assert_eq!(ops::readiness(&p.graph, &p.view(open).await?).await?, held(TaskStatus::Open));
    assert!(ops::ready_tasks(&p.graph, None).await?.is_empty(), "it is off the frontier while on hold");
    ops::release(&p.graph, open).await?;
    assert_eq!(p.stored(open).await?, (TaskStatus::Open, None));
    assert!(ops::readiness(&p.graph, &p.view(open).await?).await?.is_ready());

    let changed = p.view(open).await?.updated()?;
    // Long enough that a write would record a later time.
    tokio::time::sleep(Duration::from_millis(5)).await;
    ops::release(&p.graph, open).await?;
    assert_eq!(p.view(open).await?.updated()?, changed, "a release of no hold writes nothing");
    Ok(())
}

/// A hold that a build from before D281 left on a task that is neither open nor in progress is
/// still released, and the task keeps its status.
#[tokio::test]
async fn a_hold_left_on_a_task_that_is_neither_open_nor_in_progress_is_still_released() -> Result<()> {
    let p = project().await?;
    for status in NEITHER_OPEN_NOR_IN_PROGRESS {
        let task = p.task(status, status == TaskStatus::InReview).await?;
        p.held_unchecked(task).await?;
        ops::release(&p.graph, task).await?;
        assert_eq!(p.stored(task).await?, (status, None), "a task that is {status}");
    }
    Ok(())
}

/// Every move of a task's status ends its hold in the move's own write, so that a task is on hold
/// only until it is released or moved and no hold comes back with a later move: after each move
/// of the transition table the task stores the status the move leads to and no hold, whether the
/// hold is one this build let through or one a build from before D281 left on a task that is
/// neither open nor in progress.
#[tokio::test]
async fn every_move_of_a_task_ends_its_hold() -> Result<()> {
    use TaskStatus::*;
    let p = project().await?;
    // Where the task is, whether it needs review, the move, and where the move leads.
    let moves = [
        (Proposed, false, Verb::Approve, Open),
        (Proposed, false, Verb::Reject, Rejected),
        (InProgress, true, Verb::Submit, InReview),
        (InProgress, false, Verb::Submit, Done),
        (InReview, true, Verb::Accept, Done),
        (InReview, true, Verb::Return, InProgress),
        (Open, false, Verb::Done, Done),
        (InProgress, false, Verb::Done, Done),
        (Open, false, Verb::Cancel, Cancelled),
        (InProgress, false, Verb::Cancel, Cancelled),
        (InReview, true, Verb::Cancel, Cancelled),
        (Done, false, Verb::Reopen, Open),
        (Cancelled, false, Verb::Reopen, Open),
        (Rejected, false, Verb::Reopen, Open),
        (Open, false, Verb::Rejustify, Proposed),
        (InProgress, false, Verb::Rejustify, Proposed),
    ];
    for (from, needs_review, verb, to) in moves {
        let task = p.task(from, needs_review).await?;
        p.held_unchecked(task).await?;
        // The person makes the move: the agent, which submitted the task in review, may not
        // accept it.
        assert_eq!(p.moved(task, p.person, verb).await?, to, "{verb:?} from {from}");
        assert_eq!(p.stored(task).await?, (to, None), "{verb:?} from {from} ends the hold");
    }
    Ok(())
}

/// A task on hold that is open underneath starts as any open task does, and its start ends the
/// hold. One in progress underneath was started before it was put on hold: a start of it is
/// refused, saying that a release resumes it, and leaves it on hold.
#[tokio::test]
async fn a_start_ends_the_hold_of_an_open_task_and_is_refused_on_one_in_progress_underneath() -> Result<()> {
    let p = project().await?;
    let task = p.task(TaskStatus::Open, false).await?;
    ops::hold(&p.graph, task, REASON).await?;
    ops::start(&p.graph, p.agent, task, None).await?;
    assert_eq!(p.stored(task).await?, (TaskStatus::InProgress, None));
    assert_eq!(ops::assignee_of(&p.view(task).await?)?, Some(p.agent));

    ops::hold(&p.graph, task, REASON).await?;
    let refused = ops::start(&p.graph, p.agent, task, None).await.unwrap_err();
    assert_eq!(refused.downcast_ref(), Some(&RuleError::OnHoldInProgress), "{refused:#}");
    assert_eq!(p.stored(task).await?, (TaskStatus::InProgress, Some(REASON.to_string())), "it stays on hold");
    Ok(())
}
