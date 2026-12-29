//! A task on hold, through the operations on an in-process durable node (D281, "A task on hold has
//! the status on hold: it is in progress nowhere"): which tasks are put on hold and that each is for a
//! reason, by each way in; where a release and every other move leads; and where a task on hold is
//! listed. The comment that gives the reason of a hold is tested in hold_reason.rs, the rules beside
//! them (src/rules.rs), and the commands in crates/fwd/tests/task_hold.rs.

#[path = "common/peers.rs"]
mod peers;
#[path = "common/project.rs"]
mod project;

use ankurah::proto::NodeRequestBody;
use ankurah::{policy::DEFAULT_CONTEXT, EntityId};
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;
use fwd_core::durable;
use fwd_core::hold;
use fwd_core::model::*;
use fwd_core::ops::{self, CreateTask};
use fwd_core::project::Paths;
use fwd_core::project_graph::{ProjectGraph, ProjectGraphError};
use fwd_core::rules::{NotReadyReason, Readiness, RuleError, Verb};
use fwd_core::task_move::{self, Destination, MoveLock};
use fwd_core::working_set::{self, Extent, Holder, RecordKind, SectionKind};
use project::{project, Project, REASON};
use std::future::Future;
use std::time::Duration;

impl Project {
    /// A task the person filed, brought to `status` by the moves that lead there: the agent starts
    /// it, puts it on hold and submits it, and the person makes every other move. One that is to be in
    /// review needs review.
    async fn task(&self, status: TaskStatus, needs_review: bool) -> Result<EntityId> {
        let propose = matches!(status, TaskStatus::Proposed | TaskStatus::Rejected);
        let spec = CreateTask { title: format!("To be {status}"), propose, needs_review, ..Default::default() };
        let task = ops::create_task(&self.graph, self.person, spec).await?;
        match status {
            TaskStatus::Proposed | TaskStatus::Open => {}
            TaskStatus::InProgress => drop(ops::start(&self.graph, self.agent, task, None).await?),
            TaskStatus::OnHold => drop(ops::hold(&self.graph, self.agent, task, REASON).await?),
            TaskStatus::InReview => {
                ops::start(&self.graph, self.agent, task, None).await?;
                self.moved(task, self.agent, Verb::Submit).await?;
            }
            TaskStatus::Done => drop(self.moved(task, self.person, Verb::Done).await?),
            TaskStatus::Cancelled => drop(self.moved(task, self.person, Verb::Cancel).await?),
            TaskStatus::Rejected => drop(self.moved(task, self.person, Verb::Reject).await?),
        }
        assert_eq!(self.view(task).await?.status()?, status);
        Ok(task)
    }

    /// A task the person files, proposed or open, and assigns to the agent.
    async fn assigned(&self, title: &str, propose: bool, priority: Option<i64>) -> Result<EntityId> {
        let spec = CreateTask { title: title.into(), propose, priority, ..Default::default() };
        let task = ops::create_task(&self.graph, self.person, spec).await?;
        ops::assign(&self.graph, self.person, task, Some(self.agent)).await?;
        Ok(task)
    }

    /// Moves `task` by `verb` as `by`, with the note the moves that want one are refused without:
    /// the status the move leads to.
    async fn moved(&self, task: EntityId, by: EntityId, verb: Verb) -> Result<TaskStatus> {
        ops::transition(&self.graph, by, task, verb, Some("as the test moves it")).await
    }

    /// `task` as a command prints it, with the reason of its hold and no readiness worked out.
    async fn json(&self, task: EntityId) -> Result<serde_json::Value> {
        let read: (TaskView, TaskParts) = self.graph.get(task).await?;
        let reason = hold::reason_of(&self.graph, &read.0).await?;
        ops::json_of_task(&read, None, reason.as_deref())
    }

    /// What a move of `task` may change: its status, its assignee, when it last changed and the texts of
    /// the comments on it, oldest first.
    async fn stands(&self, task: EntityId) -> Result<Stands> {
        let view = self.view(task).await?;
        let mut comments = Vec::new();
        for (_, (said, ..)) in ops::messages_about(&self.graph, "task", task).await? {
            comments.push(ops::text(said.content())?);
        }
        Ok(Stands { status: view.status()?, assignee: ops::assignee_of(&view)?, updated: view.updated()?, comments })
    }

    /// The ids of the project's tasks with `status`, in one order whatever order they were read in.
    async fn listed(&self, status: TaskStatus) -> Result<Vec<EntityId>> {
        let read: Vec<TaskView> = self.graph.fetch(format!("status = '{status}'").as_str()).await?;
        let mut ids: Vec<EntityId> = read.iter().map(|task| task.id()).collect();
        ids.sort();
        Ok(ids)
    }
}

/// What [`Project::stands`] gives of a task.
#[derive(Debug, Clone, PartialEq)]
struct Stands {
    status: TaskStatus,
    assignee: Option<EntityId>,
    updated: i64,
    comments: Vec<String>,
}

/// Long enough that a write after it would record a later time.
async fn a_moment() {
    tokio::time::sleep(Duration::from_millis(5)).await;
}

/// A hold parks work someone could otherwise start or go on with: an open task and one in progress are
/// put on hold, each with the reason as its one comment and the assignee it has; a task of any other
/// status is refused, saying what its status is, and stays as it was. The general move of a task's
/// status puts one on hold as the hold itself does, and is refused as it is.
#[tokio::test]
async fn an_open_task_and_one_in_progress_are_put_on_hold_by_either_way_and_no_finished_one_is() -> Result<()> {
    let p = project().await?;
    for general in [false, true] {
        let hold = async |task| match general {
            false => ops::hold(&p.graph, p.agent, task, REASON).await,
            true => ops::transition(&p.graph, p.agent, task, Verb::Hold, Some(REASON)).await,
        };
        for (status, assignee) in [(TaskStatus::Open, None), (TaskStatus::InProgress, Some(p.agent))] {
            let task = p.task(status, false).await?;
            let filed = p.stands(task).await?;
            a_moment().await;
            assert_eq!(hold(task).await?, TaskStatus::OnHold, "the status it leads to");
            let held = p.stands(task).await?;
            assert!(held.updated > filed.updated, "{status}, by the general move: {general}");
            let expected =
                Stands { status: TaskStatus::OnHold, assignee, updated: held.updated, comments: vec![REASON.into()] };
            assert_eq!(held, expected, "{status}, by the general move: {general}");
        }
        for status in TaskStatus::all() {
            if matches!(status, TaskStatus::Open | TaskStatus::InProgress | TaskStatus::OnHold) {
                continue;
            }
            let task = p.task(status, status == TaskStatus::InReview).await?;
            let before = p.stands(task).await?;
            let refused = hold(task).await.unwrap_err();
            assert_eq!(refused.downcast_ref(), Some(&RuleError::NotHoldable { status }), "{refused:#}");
            assert_eq!(p.stands(task).await?, before, "a task that is {status} stays as it was");
        }
    }
    Ok(())
}

/// A task on a daemon's node, for a client to put on hold.
struct Hosted {
    daemon: peers::SqliteNode,
    project: uuid::Uuid,
    graph: ProjectGraph,
    ines: EntityId,
    task: EntityId,
}

impl Hosted {
    async fn new() -> Result<Hosted> {
        let daemon = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
        let project = uuid::Uuid::new_v4();
        let graph = ProjectGraph::ensure(daemon.context_async(DEFAULT_CONTEXT).await?, project, "test").await?;
        let ines = ops::ensure_principal(&graph, "ines", "Ines", PrincipalKind::Human, None).await?;
        let spec = CreateTask { title: "Draw the panel".into(), ..Default::default() };
        let task = ops::create_task(&graph, ines, spec).await?;
        Ok(Hosted { daemon, project, graph, ines, task })
    }

    /// What refuses the hold of the task that a client asks for while someone does `meanwhile` to it on the
    /// daemon's node, as the hold asks for the task its reason names.
    async fn refusal_of_a_hold_with(
        &self,
        meanwhile: impl Future<Output = Result<()>> + Send + 'static,
    ) -> Result<anyhow::Error> {
        let spec = CreateTask { title: "Name the page".into(), ..Default::default() };
        let named = ops::create_task(&self.graph, self.ines, spec).await?.to_base64();
        let asked_for = named.clone();
        let picks = move |request: &NodeRequestBody| format!("{request:?}").contains(&asked_for);
        let (client, mut done) = peers::client_with_a_moment(&self.daemon, picks, meanwhile).await?;
        let graph = ProjectGraph::open(client.context_async(DEFAULT_CONTEXT).await?, self.project).await?;
        let held = ops::hold(&graph, self.ines, self.task, &format!("waits for [[{named}]]")).await;
        done.try_recv()??;
        Ok(held.expect_err("the task is not one to put on hold any more"))
    }

    /// The texts of the comments on the task, wherever it is.
    async fn comments(&self) -> Result<Vec<String>> {
        let comments = ops::messages_about(&self.graph, "task", self.task).await?;
        comments.iter().map(|(_, (said, ..))| Ok(ops::text(said.content())?)).collect()
    }
}

/// A task finished by someone else while the reason of its hold is read is not put on hold: the hold is
/// refused as one of a finished task is, the task stays done, and no comment gives a reason.
#[tokio::test]
async fn a_task_finished_while_the_reason_of_its_hold_is_read_stays_done() -> Result<()> {
    let h = Hosted::new().await?;
    let (graph, ines, task) = (h.graph.clone(), h.ines, h.task);
    let finish = async move { ops::transition(&graph, ines, task, Verb::Done, None).await.map(drop) };
    let refused = h.refusal_of_a_hold_with(finish).await?;
    assert_eq!(refused.downcast_ref(), Some(&RuleError::NotHoldable { status: TaskStatus::Done }), "{refused:#}");
    assert_eq!(h.graph.get::<TaskView>(task).await?.status()?, TaskStatus::Done);
    assert!(h.comments().await?.is_empty(), "no comment gives a reason");
    Ok(())
}

/// A task moved to another project while the reason of its hold is read is not put on hold: the hold is
/// refused as one of another project's task is, and the task arrives there as it was, with the comment of
/// its move alone.
#[tokio::test]
async fn a_task_moved_while_the_reason_of_its_hold_is_read_arrives_as_it_was() -> Result<()> {
    let h = Hosted::new().await?;
    let ctx = h.daemon.context_async(DEFAULT_CONTEXT).await?;
    let there = ProjectGraph::ensure(ctx, uuid::Uuid::new_v4(), "there").await?;
    let folders = tempfile::tempdir()?;
    let paths = Paths { runtime_dir: folders.path().join("run"), data_dir: folders.path().join("data") };
    paths.ensure()?;
    let (graph, ines, task) = (h.graph.clone(), h.ines, h.task);
    let move_it = async move {
        let lock = MoveLock::take(&paths, || panic!("no other move holds the lock")).await?;
        let to = Destination::named(&graph, "there", None).await?;
        task_move::place(&graph, &[task], to, lock).await?.make(&graph, ines, None).await.map(drop)
    };
    let refused = h.refusal_of_a_hold_with(move_it).await?;
    assert!(
        matches!(refused.downcast_ref(), Some(ProjectGraphError::InAnotherProject { .. })),
        "refused as another project's: {refused:#}"
    );
    assert_eq!(there.get::<TaskView>(task).await?.status()?, TaskStatus::Open);
    assert_eq!(h.comments().await?, ["Moved from test to there."]);
    Ok(())
}

/// Through the general move of a task's status, as through the hold itself, a task is put on hold for a
/// reason that is given, is not blank and names what is there; else nothing is written.
#[tokio::test]
async fn the_general_move_puts_no_task_on_hold_without_a_reason_that_reads() -> Result<()> {
    let p = project().await?;
    let task = p.task(TaskStatus::Open, false).await?;
    let before = p.stands(task).await?;
    for note in [None, Some(""), Some(" \n "), Some("waits for [[zzzzzzzz]]")] {
        let refused = ops::transition(&p.graph, p.agent, task, Verb::Hold, note).await.unwrap_err();
        let says =
            if note.is_some_and(|note| note.contains('[')) { "zzzzzzzz" } else { "hold needs a note saying why" };
        assert!(refused.to_string().contains(says), "{note:?}: {refused:#}");
        assert_eq!(p.stands(task).await?, before, "{note:?}");
    }
    Ok(())
}

/// A task on hold is put on hold again for another reason: it stays on hold, has one comment more, and
/// says that it changed, by which the lists of what changed last go.
#[tokio::test]
async fn a_second_hold_writes_a_second_comment_and_the_task_stays_on_hold() -> Result<()> {
    let p = project().await?;
    let task = p.task(TaskStatus::OnHold, false).await?;
    let before = p.stands(task).await?;
    a_moment().await;
    assert_eq!(ops::hold(&p.graph, p.person, task, "waits for the review").await?, TaskStatus::OnHold);
    let stands = p.stands(task).await?;
    assert!(stands.updated > before.updated);
    assert_eq!(
        (stands.status, &stands.comments[..]),
        (TaskStatus::OnHold, &[REASON, "waits for the review"].map(String::from)[..])
    );
    assert_eq!(p.json(task).await?["hold_reason"], "waits for the review");
    Ok(())
}

/// A task on hold is not ready, for its status, and off the frontier; and a release returns it to open
/// whatever it was before the hold, so that it is ready again: one put on hold while open, and one put on
/// hold while in progress, which keeps its assignee. A release writes no comment.
#[tokio::test]
async fn a_release_returns_a_task_to_open_whatever_it_was_before_the_hold() -> Result<()> {
    let p = project().await?;
    for (status, assignee) in [(TaskStatus::Open, None), (TaskStatus::InProgress, Some(p.agent))] {
        let task = p.task(status, false).await?;
        ops::hold(&p.graph, p.agent, task, REASON).await?;
        let on_hold = Readiness::NotReady(vec![NotReadyReason::Status(TaskStatus::OnHold)]);
        assert_eq!(ops::readiness(&p.graph, &p.view(task).await?).await?, on_hold);
        assert!(ops::ready_tasks(&p.graph, Some(p.agent)).await?.is_empty(), "it is off the frontier while on hold");

        let held = p.stands(task).await?;
        a_moment().await;
        assert_eq!(ops::release(&p.graph, task).await?, TaskStatus::Open);
        let released = p.stands(task).await?;
        assert!(released.updated > held.updated);
        let expected =
            Stands { status: TaskStatus::Open, assignee, updated: released.updated, comments: vec![REASON.into()] };
        assert_eq!(released, expected, "on hold while {status}");
        assert!(ops::readiness(&p.graph, &p.view(task).await?).await?.is_ready());
        p.moved(task, p.person, Verb::Done).await?;
    }
    Ok(())
}

/// A release of a task that is not on hold succeeds and writes nothing, by itself and as the general move
/// of a task's status, and gives the status the task has.
#[tokio::test]
async fn a_release_of_a_task_that_is_not_on_hold_writes_nothing() -> Result<()> {
    let p = project().await?;
    for status in TaskStatus::all().filter(|status| *status != TaskStatus::OnHold) {
        let task = p.task(status, status == TaskStatus::InReview).await?;
        let before = p.stands(task).await?;
        a_moment().await;
        assert_eq!(ops::release(&p.graph, task).await?, status);
        assert_eq!(ops::transition(&p.graph, p.agent, task, Verb::Release, None).await?, status);
        assert_eq!(p.stands(task).await?, before, "a task that is {status}");
    }
    Ok(())
}

/// Every other move of a task on hold leads where it leads from in progress, in one step, and a move that
/// has nothing to say to a task on hold is refused and leaves it on hold.
#[tokio::test]
async fn a_task_on_hold_is_moved_on_as_one_in_progress_is() -> Result<()> {
    let p = project().await?;
    for (needs_review, verb, to) in [
        (true, Verb::Submit, TaskStatus::InReview),
        (false, Verb::Submit, TaskStatus::Done),
        (false, Verb::Done, TaskStatus::Done),
        (false, Verb::Cancel, TaskStatus::Cancelled),
        (false, Verb::Rejustify, TaskStatus::Proposed),
        (false, Verb::Release, TaskStatus::Open),
    ] {
        let task = p.task(TaskStatus::OnHold, needs_review).await?;
        assert_eq!(p.moved(task, p.agent, verb).await?, to, "{verb:?}");
        assert_eq!(p.view(task).await?.status()?, to, "{verb:?}");
    }
    let task = p.task(TaskStatus::OnHold, true).await?;
    let before = p.stands(task).await?;
    for verb in [Verb::Done, Verb::Approve, Verb::Reject, Verb::Accept, Verb::Return, Verb::Reopen] {
        let refused = p.moved(task, p.person, verb).await.unwrap_err();
        let rule = RuleError::InvalidTransition { from: TaskStatus::OnHold, verb };
        assert_eq!(refused.downcast_ref(), Some(&rule), "{refused:#}");
    }
    let refused = ops::transition(&p.graph, p.person, task, Verb::Cancel, None).await.unwrap_err();
    assert!(refused.to_string().contains("cancel needs a note"), "{refused:#}");
    assert_eq!(p.stands(task).await?, before);
    Ok(())
}

/// A task on hold starts as an open one does, by the start itself and by the general move of a task's
/// status: whoever starts one no one is assigned becomes its assignee, and one assigned to another is
/// refused and left as it was, its comments too.
#[tokio::test]
async fn a_start_of_a_task_open_or_on_hold_makes_the_starter_its_assignee_unless_it_is_anothers() -> Result<()> {
    let p = project().await?;
    for general in [false, true] {
        let start = async |task| match general {
            false => ops::start(&p.graph, p.agent, task, None).await,
            true => ops::transition(&p.graph, p.agent, task, Verb::Start, None).await,
        };
        for status in [TaskStatus::Open, TaskStatus::OnHold] {
            let (free, theirs) = (p.task(status, false).await?, p.task(status, false).await?);
            assert_eq!(start(free).await?, TaskStatus::InProgress);
            let started = p.stands(free).await?;
            assert_eq!((started.status, started.assignee), (TaskStatus::InProgress, Some(p.agent)), "{status}");

            ops::assign(&p.graph, p.person, theirs, Some(p.person)).await?;
            let before = p.stands(theirs).await?;
            let refused = start(theirs).await.unwrap_err().to_string();
            assert!(refused.contains("task is assigned to @tester"), "{status}, general: {general}: {refused}");
            assert_eq!(p.stands(theirs).await?, before, "{status}, general: {general}");
        }
    }
    Ok(())
}

/// A task on hold is selected as on hold and as nothing else: its JSON gives `on_hold` as its status and
/// the reason of its hold, and the lists of the open tasks and of those in progress leave it out.
/// Released, it is among the open ones and gives no reason.
#[tokio::test]
async fn a_task_on_hold_is_listed_as_on_hold_and_among_neither_the_open_nor_those_in_progress() -> Result<()> {
    let p = project().await?;
    let (open, started) = (p.task(TaskStatus::Open, false).await?, p.task(TaskStatus::InProgress, false).await?);
    let held = p.task(TaskStatus::InProgress, false).await?;
    ops::hold(&p.graph, p.agent, held, REASON).await?;
    let json = p.json(held).await?;
    assert_eq!((&json["status"], &json["hold_reason"]), (&"on_hold".into(), &REASON.into()), "{json}");
    assert_eq!(p.listed(TaskStatus::OnHold).await?, [held]);
    assert_eq!(p.listed(TaskStatus::Open).await?, [open]);
    assert_eq!(p.listed(TaskStatus::InProgress).await?, [started]);

    ops::release(&p.graph, held).await?;
    let mut both = [open, held];
    both.sort();
    assert_eq!(p.listed(TaskStatus::Open).await?, both);
    assert!(p.listed(TaskStatus::OnHold).await?.is_empty());
    let json = p.json(held).await?;
    assert_eq!((&json["status"], &json["hold_reason"]), (&"open".into(), &serde_json::Value::Null), "{json}");
    Ok(())
}

/// What a principal is assigned gives each task with its status, and the reason of its hold for a task on
/// hold alone: the tasks on hold come last, after the started ones, those to start and those proposed, by
/// priority among themselves.
#[tokio::test]
async fn what_a_principal_is_assigned_gives_the_tasks_on_hold_last_each_with_the_reason_of_its_hold() -> Result<()> {
    let p = project().await?;
    // Filed in another order than they are listed in.
    let later = p.assigned("On hold, to do later", false, Some(2)).await?;
    let sooner = p.assigned("On hold, to do sooner", false, Some(1)).await?;
    p.assigned("Proposed", true, None).await?;
    p.assigned("To start", false, None).await?;
    let started = p.assigned("Started", false, None).await?;
    ops::start(&p.graph, p.agent, started, None).await?;
    for task in [later, sooner] {
        ops::hold(&p.graph, p.agent, task, REASON).await?;
    }

    let extent =
        Extent { sections: vec![SectionKind::Assigned], ready_in: None, ready: 0, unread: 0, hold_reasons: true };
    let holdings = working_set::read(&p.graph, Holder::Principal(p.agent), &extent).await?;
    let listed: Vec<(&str, Option<TaskStatus>, Option<&str>)> = holdings[0].sections[0]
        .records
        .iter()
        .map(|r| match &r.kind {
            RecordKind::Task { status, hold_reason } => (r.title.as_str(), *status, hold_reason.as_deref()),
            other => panic!("{other:?} among the tasks assigned"),
        })
        .collect();
    assert_eq!(
        listed,
        [
            ("Started", Some(TaskStatus::InProgress), None),
            ("To start", Some(TaskStatus::Open), None),
            ("Proposed", Some(TaskStatus::Proposed), None),
            ("On hold, to do sooner", Some(TaskStatus::OnHold), Some(REASON)),
            ("On hold, to do later", Some(TaskStatus::OnHold), Some(REASON)),
        ]
    );
    Ok(())
}
