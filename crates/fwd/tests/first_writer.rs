//! A client that is the first in a store to write each of the Commons' components fwd writes,
//! through a scratch daemon's socket: no write of it waits. A daemon that does not know a
//! component's name or a property's as it stores a record of it waits one second for each, in case
//! the name is on its way, and then names the table or the column by an id for as long as the store
//! lasts. A client's own definition of a component the Commons mint never reaches the daemon, so
//! the daemon knows them because it binds each before anyone joins it, at every start: that a new
//! store gets each is tested in `fwd_core::durable` (routing's standing query of messages would
//! install `Message` and `Created` too), and the store here is a standing one, which a build that
//! knew none of them wrote. What a wait leaves behind is read from it, and not a time, which a
//! loaded machine stretches.

mod common;

use ankurah::{policy::DEFAULT_CONTEXT, Node, PermissiveAgent};
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::{anyhow, Result};
use common::Scratch;
use fwd_core::daemon::{self, Autostart};
use fwd_core::model::{AgentRole, MessagePriority, PrincipalKind};
use fwd_core::project::{self, NamedProject, Paths};
use fwd_core::project_graph::ProjectGraph;
use fwd_core::{
    intentions,
    ops::{self, CreateScope, CreateTask, MessageContext},
};
use rusqlite::{Connection, OpenFlags};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

/// The tables of the store under `paths`, and the columns of each as `<table>.<column>`.
fn tables_and_columns(paths: &Paths) -> Result<(BTreeSet<String>, BTreeSet<String>)> {
    let store = Connection::open_with_flags(paths.store_path(), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut read = store.prepare(
        "SELECT t.name, c.name FROM sqlite_schema AS t JOIN pragma_table_info(t.name) AS c WHERE t.type = 'table'",
    )?;
    let mut found = (BTreeSet::new(), BTreeSet::new());
    for row in read.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))? {
        let (table, column) = row?;
        found.1.insert(format!("{table}.{column}"));
        found.0.insert(table);
    }
    Ok(found)
}

/// Writes the store under `paths` as a build that knew none of the Commons' components left it: it
/// holds `project`'s record, and no definition of theirs.
async fn written_by_an_earlier_build(paths: &Paths, project: &NamedProject) -> Result<()> {
    let store = SqliteStorageEngine::open(paths.store_path()).await?;
    let node = Node::new_durable(Arc::new(store), PermissiveAgent::new());
    node.wait_ready().await?;
    ProjectGraph::ensure(node.context_async(DEFAULT_CONTEXT).await?, project.id, &project.name).await?;
    Ok(())
}

/// The store of a daemon that hosts one project, as its client's writes leave it.
struct Store {
    paths: Paths,
    /// The tables it had when it was last looked at.
    had: BTreeSet<String>,
}

impl Store {
    /// Says of what the client has just written, `write`, that it was the first in the store to use
    /// `components`, and that the daemon knew the name of every one of them and of each of their
    /// properties: it made a table named for each, and nothing named by an id.
    fn first_used(&mut self, write: &str, components: &[&str]) -> Result<()> {
        let (tables, columns) = tables_and_columns(&self.paths)?;
        for component in components {
            assert!(!self.had.contains(*component), "{write} is not the first to write `{component}`");
            assert!(tables.contains(*component), "{write}: no table is named `{component}`: {tables:?}");
        }
        let unnamed: Vec<&String> = tables
            .iter()
            .filter(|table| table.starts_with("m_"))
            .chain(columns.iter().filter(|column| column.contains(".p_")))
            .collect();
        assert!(unnamed.is_empty(), "{write} waited a second for the name of each of {unnamed:?}");
        self.had = tables;
        Ok(())
    }
}

/// The fourteen components of the Commons that fwd writes, each with the write that is its first use
/// here: a message posted, edited and resolved; a scope, whose title is the first `Title`; an
/// intention recorded in someone else's words, with the quotation of them; a repository that code is
/// anchored in; and a task, with its why, its done-when, its priority and its labels, beside the title
/// a scope had written before it and the description an intention had.
#[tokio::test]
async fn a_client_is_the_first_in_a_store_to_write_each_of_the_commons_components_and_waits_for_none() -> Result<()> {
    let root = Scratch::new()?;
    let paths = root.paths("run", "data");
    let checkout = root.path().join("simulator");
    std::fs::create_dir(&checkout)?;
    let options = project::InitOptions { name: Some("simulator"), ..Default::default() };
    let project = project::init(&paths, &checkout, options)?.0.project;
    written_by_an_earlier_build(&paths, &project).await?;
    let spawn = Autostart::Spawn { daemon_bin: PathBuf::from(env!("CARGO_BIN_EXE_fwd")) };
    let client = daemon::ensure_daemon(&paths, &project, spawn).await?;
    let graph = &client.graph;
    let ines = ops::ensure_principal(graph, "ines", "Ines", PrincipalKind::Human, None).await?;
    let tide = ops::add_principal(graph, "impl-tide", Some(AgentRole::Implementer), None, None, None, None).await?;
    let mut store = Store { had: tables_and_columns(&paths)?.0, paths: paths.clone() };

    let about_nothing = MessageContext::default();
    let posted = ops::post_message(graph, ines, "Name the page.", MessagePriority::Next, about_nothing).await?;
    store.first_used("posting a message", &["message", "created"])?;
    ops::edit_message(graph, ines, posted, "Name each page.").await?;
    store.first_used("editing a message", &["edited"])?;
    ops::resolve_message(graph, ines, posted).await?;
    store.first_used("resolving a message", &["closed"])?;
    ops::create_scope(graph, ines, CreateScope { title: "Reading".into(), ..Default::default() }).await?;
    store.first_used("making a scope", &["scope", "title"])?;
    let words = "The list stays.".to_string();
    intentions::create(graph, tide, "Readers keep their place", words, Some(ines)).await?;
    let made = ["intention", "description", "quotation", "attribution"];
    store.first_used("recording an intention in someone else's words", &made)?;
    for args in [&["init", "-q"][..], &["remote", "add", "origin", "git@example.com:acme/simulator.git"]] {
        fwd_core::anchoring::git(&checkout, args)?;
    }
    ops::ensure_repo(graph, &checkout).await?;
    store.first_used("recording a repository", &["repository"])?;
    ops::create_task(graph, ines, CreateTask { title: "Cap the backoff".into(), ..Default::default() }).await?;
    store.first_used("filing a task", &["reason", "acceptancecriteria", "priority", "labels"])?;

    drop(client);
    match daemon::stop(&paths).await? {
        true => Ok(()),
        false => Err(anyhow!("no daemon to stop")),
    }
}
