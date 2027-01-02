//! The daemon keeps the search index and the table of vectors: with a real daemon over a scratch store (`hosted`), what
//! the two files hold, and what `/health` says of them,
//!
//! - after each kind of change (`changes`), and over a start and many edits (`sweeps`)
//! - after a write that failed (`failed_writes`), a kill (`killed`), and the loss of a file or of the folder (`lost_files`)
//! - beside a second daemon over the same folder (`two_daemons`)
//! - as a client has it that joined the daemon (`joined`)
//!
//! and what the daemon leaves as it is stopped (`stop`). The files are read beside the daemon, as a search reads the words.

#[path = "../common/mod.rs"]
mod common;
#[path = "../common/hosted.rs"]
mod hosted;

mod changes;
mod failed_writes;
mod joined;
mod killed;
mod lost_files;
mod stop;
mod sweeps;
mod two_daemons;

use ankurah::EntityId;
use ankurah_commons::records::Title;
use anyhow::Result;
use fwd_core::model::{PrincipalKind, TaskView};
use fwd_core::ops::{self, CreateTask};
use fwd_core::project_graph::ProjectGraph;

/// Selects the ids of the records whose words hold `word`.
fn holding(word: &str) -> String {
    format!("SELECT record.id FROM words JOIN record ON record.n = words.rowid WHERE words MATCH '{word}'")
}

/// The ids of `records` as the file of words gives them, in order.
fn in_order<const N: usize>(records: [EntityId; N]) -> Vec<String> {
    let mut ids = records.map(|id| id.to_base64()).to_vec();
    ids.sort();
    ids
}

async fn ines(graph: &ProjectGraph) -> Result<EntityId> {
    ops::ensure_principal(graph, "ines", "Ines", PrincipalKind::Human, None).await
}

async fn task(graph: &ProjectGraph, by: EntityId, title: &str) -> Result<EntityId> {
    ops::create_task(graph, by, CreateTask { title: title.into(), ..Default::default() }).await
}

/// Sets the title of `task` and nothing else of it. An amendment writes the task's own component too, by which a
/// listener might hear of it that hears of no title.
async fn retitle(graph: &ProjectGraph, task: EntityId, title: &str) -> Result<()> {
    let view: TaskView = graph.get(task).await?;
    let trx = graph.begin();
    trx.edit_part::<Title>(&view).await?.title()?.set(&title.to_string())?;
    trx.commit().await?;
    Ok(())
}
