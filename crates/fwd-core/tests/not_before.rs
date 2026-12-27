//! A task's own component may leave `Task::not_before` out: on an in-process durable node, a task
//! written without the property reads as a task with no date.

use ankurah::property::{Json, Ref};
use ankurah::{policy::DEFAULT_CONTEXT, Context};
use ankurah_commons::records::{AcceptanceCriteria, Description, Labels, Priority, Reason, Title};
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;
use fwd_core::durable;
use fwd_core::model::{PrincipalKind, TaskParts, TaskStatus, TaskView};
use fwd_core::ops;
use fwd_core::project_graph::ProjectGraph;
use fwd_core::rules::{NotReadyReason, Readiness};
use serde_json::{json, Value};

/// A project alone in a store in memory: the node's context, through which the test writes a task
/// that leaves its date out, and the project's graph.
async fn context_and_project() -> Result<(Context, ProjectGraph)> {
    let node = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
    let ctx = node.context_async(DEFAULT_CONTEXT).await?;
    let graph = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "test").await?;
    Ok((ctx, graph))
}

/// What fwd's own component says of a task that leaves its date out: a component of the name of
/// `fwd_core::model::Task`, so that it is read as one, with fewer properties.
mod sparse {
    use ankurah::property::{Json, Ref};
    use ankurah::Component;
    use fwd_core::model::{Principal, Project, TaskStatus};
    use serde::{Deserialize, Serialize};

    #[derive(Component, Debug, Clone, Serialize, Deserialize)]
    pub struct Task {
        pub project: Ref<Project>,
        #[active_type(LWW)]
        pub status: TaskStatus,
        pub assignee: Option<Ref<Principal>>,
        pub needs_review: bool,
        #[active_type(LWW)]
        pub hold: Option<String>,
        pub context: Json,
        pub created_by: Ref<Principal>,
        pub created: i64,
        pub updated: i64,
        #[active_type(LWW)]
        pub closed: Option<i64>,
        #[active_type(LWW)]
        pub closed_reason: Option<String>,
    }
}

/// Such a task has no date, is ready, and takes a date like any other.
#[tokio::test]
async fn a_task_that_leaves_its_date_out_reads_as_one_with_no_date() -> Result<()> {
    let (ctx, graph) = context_and_project().await?;
    let tester = ops::ensure_principal(&graph, "tester", "Tester", PrincipalKind::Human, None).await?;
    let now = fwd_core::now_ms();
    let trx = ctx.begin();
    let undated = trx
        .create(&(
            sparse::Task {
                project: graph.project(),
                status: TaskStatus::Open,
                assignee: None,
                needs_review: false,
                hold: None,
                context: Json::new(json!({})),
                created_by: Ref::new(tester),
                created: now,
                updated: now,
                closed: None,
                closed_reason: None,
            },
            Title { title: "Written with no date".into() },
            Description { description: String::new() },
            Reason { reason: String::new() },
            AcceptanceCriteria { criteria: String::new() },
            Priority { priority: None },
            Labels { labels: Json::new(json!([])) },
        ))
        .await?
        .0
        .id();
    trx.commit().await?;

    let read: (TaskView, TaskParts) = graph.get(undated).await?;
    let (task, _) = &read;
    assert_eq!(task.not_before()?, None);
    assert_eq!(ops::json_of_task(&read, None, None)?.get("not_before"), Some(&Value::Null));
    assert!(ops::readiness(&graph, task).await?.is_ready());
    let ready = ops::ready_tasks(&graph, None).await?;
    assert_eq!(ready.iter().map(|(t, _)| t.id()).collect::<Vec<_>>(), vec![undated], "it is on the frontier");

    let ahead = now + 3_600_000;
    ops::amend(&graph, undated, ops::Amend { not_before: Some(Some(ahead)), ..Default::default() }).await?;
    assert_eq!(ops::readiness(&graph, task).await?, Readiness::NotReady(vec![NotReadyReason::NotYetDue(ahead)]));
    assert!(ops::ready_tasks(&graph, None).await?.is_empty(), "it leaves the frontier until then");
    Ok(())
}
