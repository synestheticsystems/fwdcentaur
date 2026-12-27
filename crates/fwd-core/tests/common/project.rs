//! A project whose tasks are put on hold: what the suites on a hold share.

// The suite on what a hold does to its task writes no record through the node and brings no store.
#![allow(dead_code)]

use ankurah::{policy::DEFAULT_CONTEXT, Context, EntityId};
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;
use fwd_core::durable;
use fwd_core::model::{AgentRole, PrincipalKind, TaskView};
use fwd_core::ops;
use fwd_core::project_graph::ProjectGraph;

/// Why the tasks here are put on hold.
pub const REASON: &str = "waits for the merge of pull request 12";

/// A project alone in a store: the node's context, through which a test writes what no command does,
/// the person who files its tasks and moves them, and the agent that does them.
pub struct Project {
    pub node: Context,
    pub graph: ProjectGraph,
    pub person: EntityId,
    pub agent: EntityId,
}

pub async fn project_over(store: SqliteStorageEngine) -> Result<Project> {
    let node = durable::open(store).await?.context_async(DEFAULT_CONTEXT).await?;
    let graph = ProjectGraph::ensure(node.clone(), uuid::Uuid::new_v4(), "test").await?;
    let person = ops::ensure_principal(&graph, "tester", "Tester", PrincipalKind::Human, None).await?;
    let agent =
        ops::ensure_principal(&graph, "impl-sam", "Sam", PrincipalKind::Agent, Some(AgentRole::Implementer)).await?;
    Ok(Project { node, graph, person, agent })
}

/// The project alone in a store in memory.
pub async fn project() -> Result<Project> {
    project_over(SqliteStorageEngine::open_in_memory().await?).await
}

impl Project {
    pub async fn view(&self, task: EntityId) -> Result<TaskView> {
        Ok(self.graph.get(task).await?)
    }
}
