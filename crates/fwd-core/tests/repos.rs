//! Repositories are identified by their upstream remote, never by a worktree or a directory
//! (Daniel, 2026-09-25): clones and worktrees of one upstream share one repository record.

use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::property::Json;
use ankurah_commons::git::{Repository, RepositoryView};
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;
use fwd_core::anchoring::git;
use fwd_core::durable;
use fwd_core::model::{Placement, PlacementView};
use fwd_core::ops::{self, repo_key};
use fwd_core::project_graph::ProjectGraph;
use serde_json::json;
use std::path::Path;

/// The graph of a project alone in a store in memory.
async fn project() -> Result<ProjectGraph> {
    let node = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
    let ctx = node.context_async(DEFAULT_CONTEXT).await?;
    Ok(ProjectGraph::ensure(ctx, uuid::Uuid::new_v4(), "test").await?)
}

fn init_repo(root: &Path, origin: Option<&str>) -> Result<()> {
    std::fs::create_dir_all(root)?;
    git(root, &["init", "-q", "-b", "main"])?;
    git(root, &["config", "user.email", "t@example.com"])?;
    git(root, &["config", "user.name", "t"])?;
    if let Some(url) = origin {
        git(root, &["remote", "add", "origin", url])?;
    }
    std::fs::write(root.join("f.txt"), "x\n")?;
    git(root, &["add", "f.txt"])?;
    git(root, &["commit", "-q", "-m", "init"])?;
    Ok(())
}

#[tokio::test]
async fn clones_and_worktrees_of_one_upstream_share_one_repo() -> Result<()> {
    let graph = project().await?;
    let dir = tempfile::tempdir()?;
    let main = dir.path().join("simulator");
    init_repo(&main, Some("git@github.com:Acme/simulator.git"))?;
    let worktree = dir.path().join("simulator-feat");
    git(&main, &["worktree", "add", "-q", worktree.to_str().unwrap(), "-b", "feat"])?;
    let clone = dir.path().join("elsewhere");
    init_repo(&clone, Some("https://github.com/acme/simulator"))?;

    let from_main = ops::ensure_repo(&graph, &main).await?;
    let from_worktree = ops::ensure_repo(&graph, &worktree).await?;
    let from_clone = ops::ensure_repo(&graph, &clone).await?;
    assert_eq!(from_main, from_worktree, "a worktree is the same repository");
    assert_eq!(from_main, from_clone, "another clone spelling the same upstream differently is the same repository");
    let repos = graph.all::<(PlacementView, RepositoryView)>().await?;
    assert_eq!(repos.len(), 1);
    assert_eq!(repos[0].1.name()?, "simulator", "named after the directory that registered it");

    // No remote, no identity: refused, never keyed by a directory name.
    let local = dir.path().join("local-only");
    init_repo(&local, None)?;
    let err = ops::ensure_repo(&graph, &local).await.unwrap_err().to_string();
    assert!(err.contains("no origin remote"), "{err}");
    Ok(())
}

/// A repository recorded with no default branch is still the one its upstream names: a checkout of
/// that upstream gets it, and no second one is registered. (Until repositories moved onto the
/// Commons' component, the lookup read only those with a default branch.)
#[tokio::test]
async fn a_repository_with_no_default_branch_is_found_by_its_upstream() -> Result<()> {
    let graph = project().await?;
    let trx = graph.begin();
    let recorded = Repository {
        name: "simulator".into(),
        remote_urls: Json::new(json!(["git@example.com:acme/simulator.git"])),
        default_branch: String::new(),
    };
    let id = trx.create(&(Placement { project: trx.project() }, recorded)).await?.0.id();
    trx.commit().await?;
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("simulator");
    init_repo(&root, Some("https://example.com/acme/simulator"))?;
    assert_eq!(ops::ensure_repo(&graph, &root).await?, id);
    assert_eq!(graph.all::<(PlacementView, RepositoryView)>().await?.len(), 1);
    Ok(())
}

/// Two commands at once can each record one upstream, and no read promises an order: of the
/// repositories that share one, a checkout of it gets the one with the least id, whichever was
/// recorded first. The key of each anchor made in it holds that id, so that it is one for every
/// caller.
#[tokio::test]
async fn of_two_repositories_of_one_upstream_a_checkout_gets_the_one_with_the_least_id() -> Result<()> {
    let graph = project().await?;
    let dir = tempfile::tempdir()?;
    for (upstream, least_is_first) in [("simulator", true), ("compiler", false)] {
        let recorded = async || {
            let trx = graph.begin();
            let repository = Repository {
                name: upstream.into(),
                remote_urls: Json::new(json!([format!("git@example.com:acme/{upstream}.git")])),
                default_branch: "main".into(),
            };
            let id = trx.create(&(Placement { project: trx.project() }, repository)).await?.0.id();
            // Left out of the store until its id is known, so that the two come in the order asked.
            anyhow::Ok((id, trx))
        };
        let (a, b) = (recorded().await?, recorded().await?);
        let (least, other) = if a.0 < b.0 { (a, b) } else { (b, a) };
        let expected = least.0;
        let in_order = if least_is_first { [least.1, other.1] } else { [other.1, least.1] };
        for trx in in_order {
            trx.commit().await?;
        }
        let root = dir.path().join(upstream);
        init_repo(&root, Some(&format!("https://example.com/acme/{upstream}")))?;
        assert_eq!(ops::ensure_repo(&graph, &root).await?, expected, "the least recorded first: {least_is_first}");
    }
    Ok(())
}

#[test]
fn repo_key_names_one_upstream_for_every_spelling() {
    for url in [
        "git@github.com:Org/X.git",
        "https://github.com/org/x.git",
        "https://github.com/org/x",
        "ssh://git@github.com/org/x.git",
        "ssh://git@github.com/org/x/",
        "git@github.com:/org/x.git",
        "https://github.com/org//x/",
    ] {
        assert_eq!(repo_key(url), "github.com/org/x", "{url}");
    }
    assert_ne!(repo_key("git@github.com:org/x.git"), repo_key("git@github.com:org/y.git"));
    // A port stays with its host, never as a path segment; a local path is kept as it is.
    assert_eq!(repo_key("ssh://git@gitlab.example.com:2222/team/app.git"), "gitlab.example.com:2222/team/app");
    assert_eq!(repo_key("https://Host:443/Org/X.git"), "host:443/org/x");
    assert_eq!(repo_key("/srv/git/Repo.git/"), "/srv/git/Repo");
}
