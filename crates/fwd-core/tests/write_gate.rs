//! A graph's writes held to a connection (`fwd_core::project_graph`, `write_gate`): while the gate
//! is closed a write is refused and nothing is written; while it is open a write is made; and a
//! write during which the gate closed is made in the client's node and reported as one that may
//! not have reached the node that keeps the records. A graph the gated graph opens on another
//! project keeps the gate.

use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::EntityId;
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;
use fwd_core::durable;
use fwd_core::model::{PrincipalKind, TaskView};
use fwd_core::ops::{self, CreateTask};
use fwd_core::project_graph::{ProjectGraph, ProjectGraphError, ProjectRecord};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use uuid::Uuid;

/// The titles of the tasks `graph` lists, in order.
async fn titles(graph: &ProjectGraph) -> Result<Vec<String>> {
    let mut titles = graph.all::<TaskView>().await?.iter().map(|t| Ok(t.title()?)).collect::<Result<Vec<_>>>()?;
    titles.sort();
    Ok(titles)
}

/// What the gate refused a write with, if it refused it.
fn refused(made: &Result<EntityId>) -> Option<&ProjectGraphError> {
    made.as_ref().err()?.downcast_ref()
}

fn task(title: &str) -> CreateTask {
    CreateTask { title: title.into(), ..Default::default() }
}

#[tokio::test]
async fn a_gated_graph_writes_while_its_gate_is_open_and_says_when_it_closed_during_a_write() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let node = durable::open(SqliteStorageEngine::open(&dir.path().join("fwd.sqlite")).await?).await?;
    let ctx = node.context_async(DEFAULT_CONTEXT).await?;
    let graph = ProjectGraph::ensure(ctx.clone(), Uuid::new_v4(), "alpha").await?;
    let beta = Uuid::new_v4();
    let other = ProjectGraph::ensure(ctx, beta, "beta").await?;
    let person = ops::ensure_principal(&graph, "ines", "Ines", PrincipalKind::Human, None).await?;
    let theirs = ops::ensure_principal(&other, "ines", "Ines", PrincipalKind::Human, None).await?;

    let connected = Arc::new(AtomicBool::new(false));
    let gate = connected.clone();
    let gated = graph.clone().with_write_gate(Arc::new(move || gate.load(Ordering::SeqCst)));
    let closed = ops::create_task(&gated, person, task("Written while closed")).await;
    assert!(matches!(refused(&closed), Some(ProjectGraphError::NotConnected)), "{closed:?}");
    let elsewhere = gated.graph_of_project(&ProjectRecord { record: other.record(), uuid: beta, name: "beta".into() });
    let closed = ops::create_task(&elsewhere, theirs, task("Written elsewhere while closed")).await;
    assert!(matches!(refused(&closed), Some(ProjectGraphError::NotConnected)), "{closed:?}");
    connected.store(true, Ordering::SeqCst);
    ops::create_task(&gated, person, task("Written while open")).await?;

    // Open when the write begins, closed once it has committed.
    let reads = Arc::new(AtomicUsize::new(0));
    let read = reads.clone();
    let falling = graph.clone().with_write_gate(Arc::new(move || read.fetch_add(1, Ordering::SeqCst) == 0));
    let fell = ops::create_task(&falling, person, task("Written as the connection fell")).await;
    assert!(matches!(refused(&fell), Some(ProjectGraphError::MayNotHaveReached)), "{fell:?}");

    assert_eq!(titles(&graph).await?, ["Written as the connection fell", "Written while open"]);
    assert_eq!(titles(&other).await?, Vec::<String>::new());
    Ok(())
}
