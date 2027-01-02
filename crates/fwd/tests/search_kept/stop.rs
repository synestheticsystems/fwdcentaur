//! What a daemon that is told to stop leaves, however it is told and whatever its search is at: a store that is closed.
//!
//! SQLite keeps the last writes in files beside a store for as long as it is open. They go as it is closed, so a store
//! that stands alone can be copied or moved by itself.

use crate::hosted::{has_a_write_go_on, until, Hosted};
use crate::{ines, task};
use anyhow::Result;
use fwd_core::search_contract::health::words_state::WordsLevel;

/// How a daemon is told to stop.
#[derive(Debug, Clone, Copy)]
enum ToldBy {
    /// What a command sends, and whatever restarts the daemon.
    Request,
    /// The signal of whoever ends the session of the person.
    Terminate,
    /// The signal of the key that interrupts a daemon in a terminal.
    Interrupt,
}

const EACH_WAY: [ToldBy; 3] = [ToldBy::Request, ToldBy::Terminate, ToldBy::Interrupt];

impl Hosted {
    async fn stop_as(&self, told: ToldBy) -> Result<()> {
        assert!(!self.beside_the_store()?.is_empty(), "the store is open");
        match told {
            ToldBy::Request => return self.stop().await,
            ToldBy::Terminate => self.signal("-TERM").await?,
            ToldBy::Interrupt => self.signal("-INT").await?,
        }
        assert_eq!(self.beside_the_store()?, [] as [String; 0], "the store stands alone: {told:?}");
        Ok(())
    }
}

/// A file of words is closed as its worker ends, and its last writes are taken into it then. Here they are so many that
/// this takes longer than the daemon does. A client is still joined, whose socket keeps the daemon's node until its
/// runtime is gone.
#[tokio::test]
async fn a_daemon_at_rest_closes_its_store_as_it_is_stopped() -> Result<()> {
    for told in EACH_WAY {
        let hosted = Hosted::new()?;
        let client = hosted.client(&hosted.alpha).await?;
        let ines = ines(&client.graph).await?;
        task(&client.graph, ines, "Count the lanterns").await?;
        hosted.comes_to_hold("the task", "SELECT count(*) || '' FROM record", &["1".into()]).await?;
        hosted.is_current().await?;
        hosted.words()?.execute_batch(
            "PRAGMA wal_autocheckpoint = 0;
             CREATE TABLE ballast AS
             WITH RECURSIVE part (n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM part WHERE n < 64)
             SELECT randomblob(1 << 20) FROM part",
        )?;
        hosted.stop_as(told).await?;
        drop(client);
    }
    Ok(())
}

/// Another process writes the file of words, so search waits for its turn as the daemon is stopped.
#[tokio::test]
async fn a_daemon_whose_search_waits_to_write_closes_its_store_as_it_is_stopped() -> Result<()> {
    let hosted = Hosted::new()?;
    for told in EACH_WAY {
        let client = hosted.client(&hosted.alpha).await?;
        let ines = ines(&client.graph).await?;
        hosted.is_current().await?;
        let another = hosted.words()?;
        another.execute_batch("BEGIN IMMEDIATE")?;
        task(&client.graph, ines, "Count the lanterns").await?;
        drop(client);
        hosted.stop_as(told).await?;
    }
    Ok(())
}

/// Every record has to be written again at the next start, and in the midst of that one write goes on for minutes. The
/// daemon does not wait for it.
#[tokio::test]
async fn a_daemon_whose_search_is_in_the_midst_of_a_sweep_closes_its_store_as_it_is_stopped() -> Result<()> {
    const TASKS: usize = 320;
    const WRITTEN: usize = TASKS / 2;
    let hosted = Hosted::new()?;
    let client = hosted.client(&hosted.alpha).await?;
    let ines = ines(&client.graph).await?;
    for _ in 0..TASKS {
        task(&client.graph, ines, "Count the lanterns").await?;
    }
    hosted.comes_to_hold("all of them", "SELECT count(*) || '' FROM record", &[TASKS.to_string()]).await?;
    drop(client);
    hosted.stop().await?;

    for told in EACH_WAY {
        let words = hosted.words()?;
        words.execute_batch("DROP TRIGGER IF EXISTS goes_on; UPDATE record SET version = x'00'")?;
        let is_half_way = format!("(SELECT count(*) FROM record WHERE version <> x'00') > {WRITTEN}");
        has_a_write_go_on(&words, "UPDATE", &is_half_way)?;
        drop(words);

        drop(hosted.client(&hosted.alpha).await?);
        let written = "SELECT id FROM record WHERE version <> x'00'";
        until("the sweep comes half way", || Ok(hosted.select(written)?.len() == WRITTEN)).await?;
        assert_eq!(hosted.search().await?.words.level, WordsLevel::CatchingUp);
        hosted.stop_as(told).await?;
        assert_eq!(hosted.select(written)?.len(), WRITTEN, "the write was not waited for");
    }
    Ok(())
}
