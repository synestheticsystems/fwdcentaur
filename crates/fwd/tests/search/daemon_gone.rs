//! A search whose daemon is killed while it runs ends, says so, and exits with 7, as every command does.

use crate::hosted::Hosted;
use crate::relay::{Hold, Relay};
use crate::{found, search, started, task, Ran, Waits};
use anyhow::{Context, Result};
use fwd_core::daemon::{self, PortFile};
use fwd_core::search_contract::health::words_state::{WhyNotLevel, WordsLevel};
use std::time::Duration;

/// Another process holds the folder of the search index, so there is no file to wait for.
#[tokio::test]
async fn a_daemon_that_is_killed_while_a_search_waits_for_its_file_is_said_to_have_stopped() -> Result<()> {
    let hosted = Hosted::new()?;
    std::fs::create_dir_all(hosted.paths.search_dir())?;
    let held = daemon::try_lock(&hosted.paths.search_lock())?.context("the folder is free")?;
    let client = hosted.client(&hosted.alpha).await?;
    hosted.stands(WordsLevel::NotOpenYet, Some(WhyNotLevel::FolderHeld)).await?;
    drop(client);

    let waits = Waits::of(search(&hosted, "text", &["lanterns"])).await?;
    hosted.kill().await?;
    let Ran { code, printed, said } = waits.ends().await?;
    assert_eq!((code, printed.as_str()), (Some(7), ""), "{said}");
    assert!(said.contains("the daemon stopped while this search ran; search again, which starts it"), "{said}");
    drop(held);
    Ok(())
}

/// The command joins the daemon through a relay, which holds back what the daemon says from the moment the command
/// asks for the record that it is about to print.
#[tokio::test]
async fn a_daemon_that_is_killed_while_a_search_prints_ends_it_with_no_line() -> Result<()> {
    let hosted = Hosted::new()?;
    let client = hosted.client(&hosted.alpha).await?;
    let lanterns = task(&client.graph, "Count the lanterns").await?;
    found(&hosted, &["lanterns"], "Count the lanterns").await?;
    let joined = client.pf.clone();
    drop(client);
    let relay = Relay::start(joined.port, Hold::AfterNaming { entity: lanterns, nth: 1 }).await?;
    daemon::write_port_file(&hosted.paths.port_file(), &PortFile { port: relay.port, ..joined.clone() })?;

    let searching = started(search(&hosted, "text", &["lanterns"]))?;
    let printing = tokio::time::timeout(Duration::from_secs(60), relay.holding.notified()).await;
    printing.context("the search never asked for the record")?;
    relay.close().await;
    daemon::write_port_file(&hosted.paths.port_file(), &joined)?;
    hosted.kill().await?;
    let Ran { code, printed, said } = Ran::to_the_end_of(searching).await?;
    assert_eq!((code, printed.as_str()), (Some(7), ""), "{said}");
    assert!(said.contains("closed while this command ran; run the command again"), "{said}");
    Ok(())
}
