//! The order in which the command lists tasks. A store hands them out in no order, so each list sorts
//! them by what a reader looks for first and ends on the task's id: tasks alike in all the rest come
//! in one order each time, and `--limit` cuts the same ones.

mod common;

use ankurah::EntityId;
use anyhow::{anyhow, Result};
use common::Scratch;
use fwd_core::daemon::{self, Autostart};
use fwd_core::model::{PrincipalKind, RelationKind, ScopeStatus, TaskView};
use fwd_core::ops::{self, CreateScope, CreateTask};
use fwd_core::project::{self, Paths};
use fwd_core::project_graph::ProjectGraph;
use serde_json::Value;
use std::path::PathBuf;

/// The ids of the tasks in what `fwd <args>` prints for `ines` in the project `simulator`, in the order
/// it prints them: those of the list itself, or of `tasks` where it prints more than tasks.
fn listed(paths: &Paths, args: &[&str]) -> Result<Vec<EntityId>> {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_fwd"))
        .args(["--project", "simulator", "--as", "ines", "--format", "json"])
        .args(args)
        .env("FWD_RUNTIME_DIR", &paths.runtime_dir)
        .env("FWD_DATA_DIR", &paths.data_dir)
        .env_remove("FWD_SCOPE")
        .env_remove("FWD_DAEMON_BIN")
        .output()?;
    if !out.status.success() {
        return Err(anyhow!("fwd {} failed: {}", args.join(" "), String::from_utf8_lossy(&out.stderr)));
    }
    let printed: Value = serde_json::from_slice(&out.stdout)?;
    let tasks = printed.as_array().or(printed["tasks"].as_array()).ok_or_else(|| anyhow!("no tasks in {printed}"))?;
    tasks.iter().map(|task| Ok(task["id"].as_str().unwrap_or_default().parse()?)).collect()
}

/// A task `by` files in `scope`, made at `created` and of the priority given.
async fn filed(
    graph: &ProjectGraph,
    by: EntityId,
    scope: EntityId,
    priority: Option<i64>,
    created: i64,
) -> Result<EntityId> {
    let spec = CreateTask { title: "Cap the backoff".into(), priority, scope: Some(scope), ..Default::default() };
    let task = ops::create_task(graph, by, spec).await?;
    let trx = graph.begin();
    trx.edit(&graph.get::<TaskView>(task).await?)?.created()?.set(&created)?;
    trx.commit().await?;
    Ok(task)
}

/// `fwd task list` lists by priority and then by age, the tasks of one priority and one age by their
/// ids, whichever statuses it reads, and `--limit` keeps the first of those; `fwd graph` lists every
/// task by its age and then by its id; and `fwd scope show` lists the tasks worked in the scope as they
/// came to be worked in it.
#[tokio::test]
async fn tasks_alike_in_all_a_list_sorts_by_are_listed_by_their_ids() -> Result<()> {
    let root = Scratch::new()?;
    let paths = root.paths("run", "data");
    let checkout = root.path().join("simulator");
    std::fs::create_dir(&checkout)?;
    let options = project::InitOptions { name: Some("simulator"), ..Default::default() };
    let project = project::init(&paths, &checkout, options)?.0.project;
    let spawn = Autostart::Spawn { daemon_bin: PathBuf::from(env!("CARGO_BIN_EXE_fwd")) };
    let client = daemon::ensure_daemon(&paths, &project, spawn).await?;
    let graph = &client.graph;
    let ines = ops::ensure_principal(graph, "ines", "Ines", PrincipalKind::Human, None).await?;
    let scope = CreateScope {
        title: "Replication".into(),
        intention: String::new(),
        repo: None,
        branches: Vec::new(),
        status: ScopeStatus::Active,
    };
    let scope = ops::create_scope(graph, ines, scope).await?;

    let at = |n: i64| 1_790_000_000_000 + n;
    let unranked = filed(graph, ines, scope, None, at(0)).await?;
    let later = filed(graph, ines, scope, Some(1), at(9)).await?;
    // As many as it takes for their ids to come in another order than the ids' texts, by which the
    // daemon's store happens to hand tasks out: a list that left the tie to the store would then show it.
    let mut alike: Vec<EntityId> = Vec::new();
    while alike.len() < 6 || alike.is_sorted_by_key(|id| id.to_base64()) {
        alike.push(filed(graph, ines, scope, Some(1), at(1)).await?);
        alike.sort();
    }
    // Those last by their ids first, so that the scope's own order is none of the others'.
    let in_scope: Vec<EntityId> = alike.iter().rev().copied().chain([later, unranked]).collect();
    let trx = graph.begin();
    for relation in graph.relations_to(scope, Some(RelationKind::WorkedIn)).await? {
        let task = relation.from_id()?;
        let place = in_scope.iter().position(|t| *t == task).ok_or_else(|| anyhow!("{task} was not filed here"))?;
        trx.edit(&relation)?.created()?.set(&at(place as i64))?;
    }
    trx.commit().await?;

    let by_priority = [&alike[..], &[later, unranked]].concat();
    assert_eq!(listed(&paths, &["task", "list"])?, by_priority);
    assert_eq!(listed(&paths, &["task", "list", "--status", "open"])?, by_priority);
    assert_eq!(listed(&paths, &["task", "list", "--limit", "3"])?, alike[..3], "the first by their ids");
    assert_eq!(listed(&paths, &["graph"])?, [&[unranked][..], &alike, &[later]].concat(), "oldest first");
    assert_eq!(listed(&paths, &["scope", "show", &scope.to_base64()])?, in_scope);

    drop(client);
    match daemon::stop(&paths).await? {
        true => Ok(()),
        false => Err(anyhow!("no daemon to stop")),
    }
}
