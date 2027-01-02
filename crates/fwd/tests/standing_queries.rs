//! The daemon starts on a store that holds a record it cannot read, where the record is of a kind that
//! only a standing query it can start without is of, an intention; and it does not start where routing's own
//! standing queries meet one, a relation (crates/fwd/src/services/standing_queries.rs).

mod common;

use ankurah::EntityId;
use anyhow::{bail, Result};
use fwd_core::daemon::{self, Autostart};
use fwd_core::intentions;
use fwd_core::model::*;
use fwd_core::ops::{self, CreateTask, MessageContext};
use fwd_core::project::{self, NamedProject, Paths};
use fwd_core::project_graph::ProjectGraph;
use rusqlite::Connection;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn spawn() -> Autostart {
    Autostart::Spawn { daemon_bin: PathBuf::from(env!("CARGO_BIN_EXE_fwd")) }
}

/// The store of a daemon that has stopped, which holds one project: ines, a person; tide, an agent, to
/// whom an intention is assigned, by a relation, and a task; and two comments of ines's on that task, of
/// which tide was told in one notification.
struct Written {
    _dir: common::Scratch,
    paths: Paths,
    project: NamedProject,
    ines: EntityId,
    tide: EntityId,
    task: EntityId,
    intention: EntityId,
    assignment: EntityId,
}

impl Written {
    async fn new() -> Result<Written> {
        let dir = common::Scratch::new()?;
        let paths = dir.paths("run", "data");
        let root = dir.path().join("relay");
        std::fs::create_dir(&root)?;
        let options = project::InitOptions { name: Some("relay"), ..Default::default() };
        let project = project::init(&paths, &root, options)?.0.project;
        let client = daemon::ensure_daemon(&paths, &project, spawn()).await?;
        let graph = &client.graph;
        let ines = ops::ensure_principal(graph, "ines", "Ines", PrincipalKind::Human, None).await?;
        let implementer = Some(AgentRole::Implementer);
        let tide = ops::add_principal(graph, "impl-tide", implementer, None, None, None, None).await?;
        let words = "The list stays.".to_string();
        let intention = intentions::create(graph, tide, "Readers keep their place", words, None).await?;
        let assignment = intentions::assign(graph, tide, &intention, tide).await?.id();
        let task = task_for(graph, ines, tide, "Cap the backoff").await?;
        comment(graph, ines, task).await?;
        comment(graph, ines, task).await?;
        until_one_has_grown(graph, tide).await?;
        drop(client);
        assert!(daemon::stop(&paths).await?);
        Ok(Written { _dir: dir, paths, project, ines, tide, task, intention: intention.0.id(), assignment })
    }

    /// Overwrites the state the store keeps of `record` with bytes that are none.
    fn damage(&self, record: EntityId) -> Result<()> {
        let store = Connection::open(self.paths.store_path())?;
        ankurah_storage_sqlite::register_id_bytes(&store)?;
        let sql = "UPDATE _ankurah_entity SET state_buffer = x'00' WHERE id = ?1";
        assert_eq!(store.execute(sql, [record.to_base64()])?, 1, "the store holds the record");
        Ok(())
    }

    /// What every daemon of this store wrote in its log, the first included.
    fn log(&self) -> Result<String> {
        Ok(std::fs::read_to_string(self.paths.log_path())?)
    }
}

/// A task of `by`'s, assigned to `to`.
async fn task_for(graph: &ProjectGraph, by: EntityId, to: EntityId, title: &str) -> Result<EntityId> {
    let task = ops::create_task(graph, by, CreateTask { title: title.into(), ..Default::default() }).await?;
    ops::assign(graph, by, task, Some(to)).await?;
    Ok(task)
}

async fn comment(graph: &ProjectGraph, by: EntityId, task: EntityId) -> Result<EntityId> {
    let on_the_task = MessageContext { task_id: Some(task), ..Default::default() };
    ops::post_message(graph, by, "At 30 seconds?", MessagePriority::Next, on_the_task).await
}

/// How long a test waits for a notification: it only detects one that never comes.
const MINUTE: Duration = Duration::from_secs(60);

/// Returns once a notification of `who`'s has taken in a second comment, which sets its `updated`. Until a
/// store has held one that did, a read that compares `updated` reads the state of every record, whatever its
/// kind (ankurah-storage-sqlite 0.10.2 compares there what no table has a column for), and the read that
/// looks for a notification a comment joins compares it.
async fn until_one_has_grown(graph: &ProjectGraph, who: EntityId) -> Result<()> {
    let deadline = Instant::now() + MINUTE;
    while !ops::inbox(graph, who, true).await?.iter().any(|n| matches!(n.updated(), Ok(Some(_)))) {
        if Instant::now() >= deadline {
            bail!("no notification took in the second comment");
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Ok(())
}

/// Returns once `who` has been told of the comment `message`.
async fn told_of(graph: &ProjectGraph, who: EntityId, message: EntityId) -> Result<()> {
    let deadline = Instant::now() + MINUTE;
    loop {
        let inbox = ops::inbox(graph, who, true).await?;
        for n in &inbox {
            let originator: serde_json::Value = n.originator()?.into();
            let commented = n.notification_type()? == NotificationType::TaskCommented;
            if commented && originator["message_id"] == message.to_base64() {
                return Ok(());
            }
        }
        if Instant::now() >= deadline {
            bail!("no one was told of the comment: {inbox:?}");
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// The stored state of the one intention is damaged, so that the query of intentions, which routing does not
/// listen through, fails to open. The daemon listens, names that query once in its log, lists the task made
/// before, makes another, and tells its assignee of a comment on it.
#[tokio::test]
async fn a_daemon_that_cannot_read_an_intention_starts_and_does_everything_else() -> Result<()> {
    let store = Written::new().await?;
    store.damage(store.intention)?;

    let client = daemon::ensure_daemon(&store.paths, &store.project, spawn()).await?;
    let graph = &client.graph;
    let made = task_for(graph, store.ines, store.tide, "Name the page").await?;
    let mut listed: Vec<EntityId> = graph.all::<TaskView>().await?.iter().map(|t| t.id()).collect();
    listed.sort();
    let mut both = vec![store.task, made];
    both.sort();
    assert_eq!(listed, both);
    let message = comment(graph, store.ines, made).await?;
    told_of(graph, store.tide, message).await?;
    drop(client);
    assert!(daemon::stop(&store.paths).await?);

    let log = store.log()?;
    assert_eq!(log.matches("daemon listening").count(), 2, "the daemon before the damage and the one after:\n{log}");
    assert_eq!(log.matches("without its standing query of").count(), 1, "one query is not ready:\n{log}");
    assert_eq!(log.matches("without its standing query of intentions").count(), 1, "{log}");
    Ok(())
}

/// The stored state of a relation is damaged. Routing hears of every relation, and a daemon that routed
/// without them would leave people untold, so the daemon ends before it listens and says in its log that its
/// services could not start.
#[tokio::test]
async fn a_daemon_that_cannot_read_a_relation_does_not_start() -> Result<()> {
    let store = Written::new().await?;
    store.damage(store.assignment)?;

    let started = daemon::ensure_daemon(&store.paths, &store.project, spawn()).await;
    let log = store.log()?;
    assert!(started.is_err(), "no daemon answers:\n{log}");
    assert!(!daemon::daemon_alive(&store.paths)?, "the daemon has ended:\n{log}");
    assert_eq!(log.matches("daemon listening").count(), 1, "only the daemon before the damage listened:\n{log}");
    assert_eq!(log.matches("starting the daemon's services").count(), 1, "{log}");
    Ok(())
}
