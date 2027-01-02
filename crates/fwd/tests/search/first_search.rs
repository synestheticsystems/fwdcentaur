//! A search that starts the daemon itself, which answers before it has opened its search index.

use crate::hosted::Hosted;
use crate::{found, ran, search, task, Ran, Waits};
use anyhow::{Context, Result};
use fwd_core::daemon;

/// What the first line says while the words of an earlier daemon are compared with the store.
const COMPARED: &str = "; the search index is being compared with the store since the daemon started, so the newest changes may be missing";

/// Whether it is answered rests on how soon the daemon has made its file, so either end is right, and neither leaves
/// the searcher to think that there is nothing.
#[tokio::test]
async fn the_first_search_on_a_new_folder_is_answered_or_told_that_the_index_is_still_being_made() -> Result<()> {
    let hosted = Hosted::new()?;
    let Ran { code, printed, said } = ran(&hosted, "text", &["lanterns"])?;
    let (first, last) = (printed.lines().next().unwrap_or_default(), printed.lines().last().unwrap_or_default());
    let is_level = !first.contains("still being filled") && !first.contains("being compared");
    match code {
        Some(0) => assert!(
            first.starts_with("0 of 0 in alpha")
                && (is_level || last.contains("do not take it that there is nothing; search again later")),
            "{printed}"
        ),
        _ => {
            assert_eq!((code, printed.as_str()), (Some(1), ""));
            assert!(said.contains("the daemon is still making the search index; search again in a moment"), "{said}");
        }
    }
    hosted.stop().await
}

/// Another process holds the folder of the search index as the search starts the daemon, so there is no file, or only that
/// of the daemon before. It lets the folder go while the search waits. The daemon tries again a second later, and the
/// search has five in all: on a machine that is slower than that it says so.
#[tokio::test]
async fn a_search_that_comes_before_the_daemon_has_its_file_waits_for_it() -> Result<()> {
    for over_a_file in [false, true] {
        let hosted = Hosted::new()?;
        std::fs::create_dir_all(hosted.paths.search_dir())?;
        if over_a_file {
            leaves_a_file(&hosted).await?;
        }
        let held = daemon::try_lock(&hosted.paths.search_lock())?.context("the folder is free")?;
        let waits = Waits::of(search(&hosted, "text", &["lanterns"])).await?;
        drop(held);
        let Ran { code, printed, said } = waits.ends().await?;
        let first = if over_a_file { "1 of 1 in alpha" } else { "0 of 0 in alpha" };
        match code {
            Some(0) => assert!(printed.starts_with(first), "{printed}"),
            _ => {
                assert_eq!(code, Some(1), "{said}");
                assert!(said.contains("the daemon has no search index open: another process"), "{said}");
            }
        }
        hosted.stop().await?;
    }
    Ok(())
}

/// Has a daemon fill the search index with a task about lanterns, and stops it.
async fn leaves_a_file(hosted: &Hosted) -> Result<()> {
    let client = hosted.client(&hosted.alpha).await?;
    task(&client.graph, "Count the lanterns").await?;
    found(hosted, &["lanterns"], "Count the lanterns").await?;
    hosted.is_current().await?;
    drop(client);
    hosted.stop().await
}

#[tokio::test]
async fn a_search_that_starts_a_daemon_over_the_file_of_the_one_before_says_that_the_newest_may_be_missing(
) -> Result<()> {
    let hosted = Hosted::new()?;
    leaves_a_file(&hosted).await?;
    let Ran { code, printed, said } = ran(&hosted, "text", &["lanterns"])?;
    assert_eq!(code, Some(0), "{said}");
    let first = printed.lines().next().unwrap_or_default();
    let level = "1 of 1 in alpha, for ines in no scope, with nothing active for you; words only";
    assert!(first.contains(COMPARED) || first.starts_with(level), "{printed}");
    assert!(printed.contains("Count the lanterns"), "{printed}");
    hosted.stop().await
}
