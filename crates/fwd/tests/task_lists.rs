//! The order in which the command lists tasks. A store hands them out in no order, so each list sorts
//! them by what a reader looks for first and ends on the task's id: tasks alike in all the rest come
//! in one order each time, and `--limit` cuts the same ones. A list that cannot place a task among the
//! others fails.

mod common;
#[path = "common/environment.rs"]
mod environment;

use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::property::Json;
use ankurah::{EntityId, View};
use ankurah_commons::records::{AcceptanceCriteria, Description, Labels, Reason, Title};
use anyhow::{anyhow, Result};
use common::Scratch;
use fwd_core::daemon::{self, Autostart, Client};
use fwd_core::model::{PrincipalKind, RelationKind, ScopeStatus, TaskView};
use fwd_core::ops::{self, CreateScope, CreateTask};
use fwd_core::project::{self, Paths};
use fwd_core::project_graph::ProjectGraph;
use serde_json::{json, Value};
use std::path::PathBuf;

/// The Commons' `Priority`, known to a store by the ids the Commons minted it and its property with, as a
/// text, which its getter does not read.
mod in_words {
    use ankurah::Component;
    use serde::{Deserialize, Serialize};

    #[derive(Component, Debug, Clone, Serialize, Deserialize)]
    #[component(id = "ZI5B6rKoYubJUN4hmRHtjFqo63uRKFdWnEo7NyNOSuw", no_ffi)]
    pub struct Priority {
        #[active_type(LWW)]
        #[property(id = "hnTF-C5uorpk5KErVjv4sp-ynlALIA-nav88CCHbnPs")]
        pub priority: Option<String>,
    }
}

/// The ids of the tasks in what `fwd <args>`, run in the checkout of `simulator`, prints for `ines`, in
/// the order it prints them: those of the list itself, or of `tasks` where it prints more than tasks.
fn listed(simulator: &Simulator, args: &[&str]) -> Result<Vec<EntityId>> {
    let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_fwd"));
    command
        .args(["--project", "simulator", "--as", "ines", "--format", "json"])
        .args(args)
        .current_dir(&simulator.checkout)
        .env("FWD_RUNTIME_DIR", &simulator.paths.runtime_dir)
        .env("FWD_DATA_DIR", &simulator.paths.data_dir);
    for name in environment::OF_THE_CALLER {
        command.env_remove(name);
    }
    let out = command.output()?;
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

/// The project `simulator` in a daemon of its own, its checkout, and a client of that daemon. Whoever
/// takes it ends the daemon with [`stopped`].
struct Simulator {
    _root: Scratch,
    checkout: PathBuf,
    paths: Paths,
    client: Client,
    ines: EntityId,
}

async fn simulator() -> Result<Simulator> {
    let root = Scratch::new()?;
    let paths = root.paths("run", "data");
    let checkout = root.path().join("simulator");
    std::fs::create_dir(&checkout)?;
    let options = project::InitOptions { name: Some("simulator"), ..Default::default() };
    let project = project::init(&paths, &checkout, options)?.0.project;
    let spawn = Autostart::Spawn { daemon_bin: PathBuf::from(env!("CARGO_BIN_EXE_fwd")) };
    let client = daemon::ensure_daemon(&paths, &project, spawn).await?;
    let ines = ops::ensure_principal(&client.graph, "ines", "Ines", PrincipalKind::Human, None).await?;
    Ok(Simulator { _root: root, checkout, paths, client, ines })
}

async fn stopped(simulator: Simulator) -> Result<()> {
    drop(simulator.client);
    match daemon::stop(&simulator.paths).await? {
        true => Ok(()),
        false => Err(anyhow!("no daemon to stop")),
    }
}

/// `fwd task list` lists by priority and then by age, the tasks of one priority and one age by their
/// ids, whichever statuses it reads, and `--limit` keeps the first of those; `fwd graph` lists every
/// task by its age and then by its id; and `fwd scope show` lists the tasks worked in the scope as they
/// came to be worked in it.
#[tokio::test]
async fn tasks_alike_in_all_a_list_sorts_by_are_listed_by_their_ids() -> Result<()> {
    let s = simulator().await?;
    let (graph, ines) = (&s.client.graph, s.ines);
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
    assert_eq!(listed(&s, &["task", "list"])?, by_priority);
    assert_eq!(listed(&s, &["task", "list", "--status", "open"])?, by_priority);
    assert_eq!(listed(&s, &["task", "list", "--limit", "3"])?, alike[..3], "the first by their ids");
    assert_eq!(listed(&s, &["graph"])?, [&[unranked][..], &alike, &[later]].concat(), "oldest first");
    assert_eq!(listed(&s, &["scope", "show", &scope.to_base64()])?, in_scope);

    stopped(s).await
}

/// A task whose priority does not read has a place among the others that no one can tell, and the limit
/// might cut it: the list fails, however few tasks it is asked for.
#[tokio::test]
async fn a_list_that_a_priority_does_not_read_in_fails_and_cuts_no_task_unsaid() -> Result<()> {
    let s = simulator().await?;
    let spec = |title: &str| CreateTask { title: title.into(), priority: Some(1), ..Default::default() };
    let first = ops::create_task(&s.client.graph, s.ines, spec("Cap the backoff")).await?;
    assert_eq!(listed(&s, &["task", "list", "--limit", "1"])?, [first]);
    let unread = (
        s.client.graph.get::<TaskView>(first).await?.to_model()?,
        Title { title: "Retry on disconnect".into() },
        Description { description: String::new() },
        Reason { reason: String::new() },
        AcceptanceCriteria { criteria: String::new() },
        in_words::Priority { priority: Some("now".into()) },
        Labels { labels: Json::new(json!([])) },
    );
    let trx = s.client.node.context_async(DEFAULT_CONTEXT).await?.begin();
    trx.create(&unread).await?;
    trx.commit().await?;
    let refused = listed(&s, &["task", "list", "--limit", "1"]).unwrap_err().to_string();
    assert!(refused.contains("now"), "{refused}");
    stopped(s).await
}
