//! The scopes `fwd scope list` and `fwd graph` print come the one made first first, since a read of
//! the graph promises no order (`fwd_core::ops::scopes_oldest_first`, whose test states how it
//! settles a tie).

mod common;
#[path = "common/environment.rs"]
mod environment;

use anyhow::{anyhow, Result};
use common::Scratch;
use fwd_core::daemon::{self, Autostart};
use fwd_core::model::{PrincipalKind, ScopeView};
use fwd_core::ops::{self, CreateScope};
use fwd_core::project;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::Command;

#[tokio::test]
async fn the_lists_of_scopes_print_the_one_made_first_first() -> Result<()> {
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
    let mut ids = Vec::new();
    for title in ["Replication", "Hosting", "Search"] {
        ids.push(ops::create_scope(graph, ines, CreateScope { title: title.into(), ..Default::default() }).await?);
    }
    // The one with the least id is neither the first made nor the last, so that neither the ids'
    // order nor its reverse is the list's.
    ids.sort();
    let trx = graph.begin();
    for (id, at) in ids.iter().zip([20, 10, 30]) {
        trx.edit(&graph.get::<ScopeView>(*id).await?)?.created()?.set(&at)?;
    }
    trx.commit().await?;
    let expected = json!([ids[1].to_base64(), ids[0].to_base64(), ids[2].to_base64()]);

    let printed = |args: &[&str]| -> Result<Value> {
        let mut command = Command::new(env!("CARGO_BIN_EXE_fwd"));
        command
            .current_dir(&checkout)
            .args(["--format", "json", "--as", "ines"])
            .args(args)
            .env("FWD_RUNTIME_DIR", &paths.runtime_dir)
            .env("FWD_DATA_DIR", &paths.data_dir);
        for name in environment::OF_THE_CALLER {
            command.env_remove(name);
        }
        let out = command.output()?;
        if !out.status.success() {
            return Err(anyhow!("fwd {} failed: {}", args.join(" "), String::from_utf8_lossy(&out.stderr)));
        }
        Ok(serde_json::from_slice(&out.stdout)?)
    };
    let ids_of = |scopes: &Value| scopes.as_array().into_iter().flatten().map(|s| s["id"].clone()).collect::<Value>();
    assert_eq!(ids_of(&printed(&["scope", "list"])?), expected, "fwd scope list");
    assert_eq!(ids_of(&printed(&["graph"])?["scopes"]), expected, "fwd graph");
    Ok(())
}
