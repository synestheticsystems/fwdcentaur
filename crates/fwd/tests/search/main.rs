//! `fwd search`, as a person or an agent runs it, with a real daemon over a scratch store (`common/hosted.rs`):
//!
//! - what it answers, as text and as JSON, for whom, and how it reads its words (`answers`)
//! - what it answers a Codex thread in whose shell it is typed (`thread_in_its_shell`)
//! - over a store that no daemon has run on, and over the search index of the daemon before (`first_search`)
//! - when its daemon goes away while it runs (`daemon_gone`)
//! - asked by the tool of the daemon's MCP endpoint (`tool`)
//! - while the search index holds less than the store (`not_level`), and where there is none to go by (`no_index`)
//!
//! What it says at each state of the search index, those among them that no test can bring a real daemon into, is held
//! in `src/search/`, where a test has the daemon say what it likes. That a search in one project prints nothing of
//! another is held with every other read (`isolation.rs`).

#[path = "../common/codex_thread.rs"]
mod codex_thread;
#[path = "../common/command.rs"]
mod command;
#[path = "../common/mod.rs"]
mod common;
#[path = "../common/hosted.rs"]
mod hosted;
#[path = "../common/relay.rs"]
mod relay;

mod answers;
mod daemon_gone;
mod first_search;
mod no_index;
mod not_level;
mod thread_in_its_shell;
mod tool;

use ankurah::EntityId;
use anyhow::{bail, ensure, Context, Result};
use fwd_core::model::PrincipalKind;
use fwd_core::ops::{self, CreateTask};
use fwd_core::project_graph::ProjectGraph;
use hosted::{Hosted, MINUTE};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::{Child, ChildStderr};

/// How a search ended and what it printed.
struct Ran {
    code: Option<i32>,
    printed: String,
    said: String,
}

impl Ran {
    fn of(output: Output) -> Result<Ran> {
        let Output { status, stdout, stderr } = output;
        Ok(Ran { code: status.code(), printed: String::from_utf8(stdout)?, said: String::from_utf8(stderr)? })
    }

    /// How `searching` ends, which it must within a minute.
    async fn to_the_end_of(searching: Child) -> Result<Ran> {
        let ended = tokio::time::timeout(MINUTE, searching.wait_with_output()).await;
        Ran::of(ended.context("the search never ended")??)
    }
}

/// Starts `search`, which is ended with its handle where it has not ended by itself.
fn started(mut search: Command) -> Result<Child> {
    search.stdout(Stdio::piped()).stderr(Stdio::piped());
    Ok(tokio::process::Command::from(search).kill_on_drop(true).spawn()?)
}

/// A search that waits for the file of its daemon's search index, as it tells its log.
struct Waits {
    searching: Child,
    log: BufReader<ChildStderr>,
}

impl Waits {
    /// Runs `search` until it waits, which it must within a minute.
    async fn of(mut search: Command) -> Result<Waits> {
        search.env("RUST_LOG", "fwd=debug");
        let mut searching = started(search)?;
        let mut log = BufReader::new(searching.stderr.take().context("no standard error")?);
        let (mut said, mut line) = (String::new(), String::new());
        let waits = async {
            while !line.contains("waiting for the search index") {
                said += &std::mem::take(&mut line);
                if log.read_line(&mut line).await? == 0 {
                    bail!("the search ended without waiting, with {}:\n{said}", searching.wait().await?);
                }
            }
            Ok(())
        };
        tokio::time::timeout(MINUTE, waits).await.context("the search neither waited nor ended")??;
        Ok(Waits { searching, log })
    }

    /// How it ended, and what it said from the moment it began to wait.
    async fn ends(mut self) -> Result<Ran> {
        let mut said = String::new();
        let read = tokio::time::timeout(MINUTE, self.log.read_to_string(&mut said)).await;
        read.context("the search waited and never ended")??;
        Ok(Ran { said, ..Ran::to_the_end_of(self.searching).await? })
    }
}

/// `fwd --project alpha search <args>` for Ines, outside every checkout and every session.
fn search(hosted: &Hosted, format: &str, args: &[&str]) -> Command {
    let mut command = command::fwd_in(format, &hosted.paths, &[&["--project", "alpha", "search"], args].concat());
    command.env_remove("RUST_LOG").env("FWD_HANDLE", "ines");
    command.current_dir(hosted.scratch.path()).stdin(Stdio::null());
    command
}

fn ran(hosted: &Hosted, format: &str, args: &[&str]) -> Result<Ran> {
    Ran::of(search(hosted, format, args).output()?)
}

/// The text of the answer to `args` once it holds `wanted`. The daemon takes a change in a moment after it was made.
async fn found(hosted: &Hosted, args: &[&str], wanted: &str) -> Result<String> {
    let deadline = Instant::now() + MINUTE;
    loop {
        let Ran { code, printed, said } = ran(hosted, "text", args)?;
        if code == Some(0) && printed.contains(wanted) {
            return Ok(printed);
        }
        ensure!(Instant::now() < deadline, "{args:?} finds {wanted}: {code:?}\n{printed}\n{said}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn ines(graph: &ProjectGraph) -> Result<EntityId> {
    ops::ensure_principal(graph, "ines", "Ines", PrincipalKind::Human, None).await
}

async fn task(graph: &ProjectGraph, title: &str) -> Result<EntityId> {
    ops::create_task(graph, ines(graph).await?, CreateTask { title: title.into(), ..Default::default() }).await
}
