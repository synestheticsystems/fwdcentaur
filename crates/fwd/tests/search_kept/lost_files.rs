//! What search does at a start over a folder that lacks one of its files, holds a damaged one, or is not there.

use crate::hosted::Hosted;
use crate::{holding, in_order, ines, task};
use anyhow::Result;
use fwd_core::backup;
use fwd_core::model::TaskView;
use fwd_core::search_contract::health::search_health::{TableLevel, TableState};
use fwd_core::search_contract::health::words_state::{WhyNotLevel, WordsLevel};
use fwd_core::search_contract::modules::embedded_text::EmbeddedText;
use fwd_search::SearchedKind;

#[tokio::test]
async fn a_file_that_is_deleted_is_made_again_at_the_next_start_and_the_other_stands() -> Result<()> {
    let hosted = Hosted::new()?;
    let client = hosted.client(&hosted.alpha).await?;
    let ines = ines(&client.graph).await?;
    let lanterns = task(&client.graph, ines, "Count the lanterns").await?;
    hosted.comes_to_hold("the task", &holding("lanterns"), &in_order([lanterns])).await?;
    let alpha = client.graph.record();
    drop(client);
    hosted.stop().await?;
    hosted.holds_vectors(alpha, &[(lanterns, SearchedKind::Task, EmbeddedText::of("Count the lanterns", ""))])?;
    let vectors = hosted.vectors()?;
    assert_eq!(vectors.len(), 1);
    let open = TableState { level: TableLevel::Open, reason: None };

    hosted.loses(&hosted.paths.search_words_path())?;
    drop(hosted.client(&hosted.alpha).await?);
    assert_eq!(hosted.is_current().await?.vectors, open);
    assert_eq!(hosted.select(&holding("lanterns"))?, in_order([lanterns]));
    hosted.stop().await?;
    assert_eq!(hosted.vectors()?, vectors, "the table stands");

    hosted.loses(&hosted.paths.search_vectors_path())?;
    drop(hosted.client(&hosted.alpha).await?);
    assert_eq!(hosted.is_current().await?.vectors, open);
    assert_eq!(hosted.vectors()?, [] as [String; 0], "a build without a model makes no vector");
    assert_eq!(hosted.select(&holding("lanterns"))?, in_order([lanterns]), "the words stand");
    hosted.stop().await
}

#[tokio::test]
async fn a_daemon_over_a_restored_backup_fills_the_words_by_itself() -> Result<()> {
    let hosted = Hosted::new()?;
    let client = hosted.client(&hosted.alpha).await?;
    let ines = ines(&client.graph).await?;
    let lanterns = task(&client.graph, ines, "Count the lanterns").await?;
    hosted.comes_to_hold("the task", &holding("lanterns"), &in_order([lanterns])).await?;
    let backup = backup::take(&hosted.paths, &hosted.scratch.path().join("backups"), 1)?.backup;
    drop(client);
    hosted.stop().await?;

    let restored = hosted.by_another("restored-run", "restored");
    backup::restore(&restored.paths, &backup, &restored.paths.data_dir)?;
    assert!(!restored.paths.search_dir().exists(), "a backup holds nothing of search");
    drop(restored.client(&restored.alpha).await?);
    restored.is_current().await?;
    assert_eq!(restored.select(&holding("lanterns"))?, in_order([lanterns]));
    restored.stop().await
}

#[tokio::test]
async fn a_damaged_file_of_words_ends_search_alone_and_does_so_again_at_the_next_start() -> Result<()> {
    let hosted = Hosted::new()?;
    let damaged = "no database at all, ".repeat(100);
    std::fs::create_dir_all(hosted.paths.search_dir())?;
    std::fs::write(hosted.paths.search_words_path(), &damaged)?;
    for title in ["Count the lanterns", "Mend the nets"] {
        let client = hosted.client(&hosted.alpha).await?;
        hosted.stands(WordsLevel::Failed, Some(WhyNotLevel::Failed)).await?;
        let ines = ines(&client.graph).await?;
        let made = task(&client.graph, ines, title).await?;
        client.graph.get::<TaskView>(made).await?;
        assert_eq!(hosted.search().await?.words.level, WordsLevel::Failed);
        drop(client);
        hosted.stop().await?;
        assert_eq!(std::fs::read_to_string(hosted.paths.search_words_path())?, damaged, "it is left as it is");
    }
    assert_eq!(hosted.logged("search has stopped until the daemon is started again")?, 2, "once at each start");
    Ok(())
}
