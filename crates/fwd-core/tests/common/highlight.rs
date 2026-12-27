//! A highlight on a file of no checkout, for the suites that need a record of its kind.

use ankurah::property::{Json, Ref};
use ankurah::EntityId;
use ankurah_commons::git::Repository;
use anyhow::Result;
use fwd_core::model::{CodeAnchor, DiffSide, Placement};
use fwd_core::project_graph::ProjectGraph;
use serde_json::json;

/// A highlight on the whole of a file of `graph`'s project, made by `by`, in a repository of its
/// own.
pub async fn whole_file(graph: &ProjectGraph, by: EntityId) -> Result<EntityId> {
    let trx = graph.begin();
    let repository = Repository {
        name: "simulator".into(),
        remote_urls: Json::new(json!(["git@example.com:acme/simulator.git"])),
        default_branch: "main".into(),
    };
    let repo = trx.create(&(Placement { project: trx.project() }, repository)).await?.0.id();
    let anchor = trx
        .create(&CodeAnchor {
            project: graph.project(),
            repo,
            path: "src/net/ws.rs".into(),
            anchor_key: Some("fwd-anchor:1:00".into()),
            span_key: None,
            basis_blob: None,
            head_blob: None,
            index_blob: None,
            nearest_blob: None,
            basis_patch: None,
            blob_sha: None,
            commit_sha: None,
            side: DiffSide::Worktree,
            start_line: 0,
            end_line: 0,
            whole_file: Some(true),
            anchored_text: String::new(),
            context_before: String::new(),
            context_after: String::new(),
            pieces: Json::new(json!([])),
            symbol_path: None,
            created_by: Ref::new(by),
            created: fwd_core::now_ms(),
        })
        .await?
        .id();
    trx.commit().await?;
    Ok(anchor)
}
