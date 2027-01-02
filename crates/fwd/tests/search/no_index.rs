//! A search where there is no file that it can go by: it ends with no line, and says which file it looked for.

use crate::codex_thread::Thread;
use crate::hosted::Hosted;
use crate::tool::Endpoint;
use crate::{found, ran, task, Ran};
use anyhow::{Context, Result};
use fwd_core::backup;
use fwd_core::search_contract::health::words_state::{WhyNotLevel, WordsLevel};
use serde_json::json;

/// What a search says of a file that is not there while its daemon keeps one.
async fn is_not_the_daemons(hosted: &Hosted) -> Result<()> {
    let Ran { code, printed, said } = ran(hosted, "text", &["lanterns"])?;
    assert_eq!((code, printed.as_str()), (Some(1), ""));
    let (port, file) = (hosted.running().await?.pf.port, hosted.paths.search_words_path());
    let other = format!("the daemon on port {port} keeps a search index, and {} is not it. Either", file.display());
    assert!(said.contains(&other), "{said}");
    assert!(!file.exists(), "a search makes no file");
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_damaged_index_is_named_and_gives_no_answer_by_the_command_or_the_tool() -> Result<()> {
    let hosted = Hosted::new()?;
    let (file, damaged) = (hosted.paths.search_words_path(), "no database at all, ".repeat(100));
    std::fs::create_dir_all(hosted.paths.search_dir())?;
    std::fs::write(&file, &damaged)?;
    let client = hosted.client(&hosted.alpha).await?;
    task(&client.graph, "Count the lanterns").await?;
    hosted.stands(WordsLevel::Failed, Some(WhyNotLevel::Failed)).await?;

    let Ran { code, printed, said } = ran(&hosted, "text", &["lanterns"])?;
    assert_eq!((code, printed.as_str()), (Some(1), ""));
    let endpoint = Endpoint::of(&hosted).await?;
    let refused = endpoint.searches(&Thread::top("t-quay"), json!({"query": "lanterns"})).await;
    let by_the_tool = refused.err().context("the tool answered")?.to_string();
    for said in [said, by_the_tool] {
        assert!(said.contains(&format!("the search index {}", file.display())), "{said}");
        let folder = format!("This command goes by the data folder {}", hosted.paths.data_dir.display());
        assert!(said.contains(&folder), "{said}");
    }
    assert_eq!(std::fs::read_to_string(&file)?, damaged);
    drop((endpoint, client));
    hosted.stop().await
}

/// The command goes by the runtime folder of a daemon that runs and by a data folder that was restored beside that
/// daemon's own. A backup holds no search index.
#[tokio::test]
async fn a_search_by_the_data_folder_of_no_daemon_says_that_its_daemon_keeps_another() -> Result<()> {
    let hosted = Hosted::new()?;
    let client = hosted.client(&hosted.alpha).await?;
    task(&client.graph, "Count the lanterns").await?;
    found(&hosted, &["lanterns"], "Count the lanterns").await?;
    hosted.is_current().await?;
    let backup = backup::take(&hosted.paths, &hosted.scratch.path().join("backups"), 1)?.backup;
    let restored = hosted.by_another("restored-run", "restored");
    backup::restore(&restored.paths, &backup, &restored.paths.data_dir)?;

    is_not_the_daemons(&hosted.by_another("run", "restored")).await?;
    found(&hosted, &["lanterns"], "Count the lanterns").await?;
    drop(client);
    hosted.stop().await
}

#[tokio::test]
async fn an_index_that_is_deleted_while_the_daemon_runs_is_missed_until_the_next_start_makes_it_again() -> Result<()> {
    let hosted = Hosted::new()?;
    let client = hosted.client(&hosted.alpha).await?;
    task(&client.graph, "Count the lanterns").await?;
    found(&hosted, &["lanterns"], "Count the lanterns").await?;
    hosted.is_current().await?;
    hosted.loses(&hosted.paths.search_words_path())?;
    is_not_the_daemons(&hosted).await?;

    drop(client);
    hosted.stop().await?;
    found(&hosted, &["lanterns"], "Count the lanterns").await?;
    hosted.stop().await
}
