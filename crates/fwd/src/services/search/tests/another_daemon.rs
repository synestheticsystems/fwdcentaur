//! Another daemon over the same data folder, which a runtime folder of its own makes possible. Of what is written through
//! it no query of this one's hears.

use super::*;
use fwd_search::SearchIndex;

const IN_DOUBT: (WordsLevel, Option<WhyNotLevel>) = (WordsLevel::Behind, Some(WhyNotLevel::ViewInDoubt));

/// The other one has ended by the time this one is told to keep the files, which so finds the folder free.
#[tokio::test(flavor = "multi_thread")]
async fn what_another_daemon_filled_while_the_queries_opened_stands_and_the_words_are_in_doubt() -> Result<()> {
    let harbour = Harbour::new().await?;
    std::fs::create_dir_all(harbour.paths().search_dir())?;
    let another = try_lock(&harbour.paths().search_lock())?;
    assert!(another.is_some());
    let search = harbour.search();
    harbour.holds(&lacking("made through the other"))?;
    drop(another);

    harbour.keeps(&search, harbour.reads_as_the_daemon());
    let lanterns = harbour.task("Count the lanterns").await?;
    stand(&search, IN_DOUBT).await;
    until("this one's is found beside it", || {
        let held = harbour.holding("lanterns");
        held.is_ok_and(|held| held.len() == 2 && held.contains(&lanterns.to_base64()))
    })
    .await;
    assert!(harbour.holding("lanterns")?.contains(&"made through the other".to_owned()));
    assert_eq!(words(&search), IN_DOUBT);
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn no_other_daemon_gets_the_folder_from_before_the_queries_open_until_the_service_stops() -> Result<()> {
    let harbour = Harbour::new().await?;
    let search = harbour.search();
    assert!(try_lock(&harbour.paths().search_lock())?.is_none(), "nothing is kept yet");
    search.stop();
    assert!(try_lock(&harbour.paths().search_lock())?.is_some());
    Ok(())
}

/// Another process fills the file of words and does not hold the folder. Whoever holds the folder could not fill the file
/// then, and would keep others from it for nothing.
#[tokio::test(flavor = "multi_thread")]
async fn while_the_file_of_words_alone_is_held_the_folder_is_free_and_is_told_as_held() -> Result<()> {
    let harbour = Harbour::new().await?;
    let lanterns = harbour.task("Count the lanterns").await?;
    let another = SearchIndex::open(&harbour.paths().search_words_path())?;
    let search = harbour.search();
    harbour.keeps(&search, harbour.reads_as_the_daemon());
    stand(&search, (WordsLevel::NotOpenYet, Some(WhyNotLevel::FolderHeld))).await;
    harbour.is_let_go().await;
    assert_eq!(words(&search), (WordsLevel::NotOpenYet, Some(WhyNotLevel::FolderHeld)));
    drop(another);
    stand(&search, IN_DOUBT).await;
    found(&harbour, "lanterns", [lanterns]).await;
    Ok(())
}

/// A file stands where the folder is to be until the test has looked, so nobody can say whether another daemon held it.
#[tokio::test(flavor = "multi_thread")]
async fn a_lock_that_cannot_be_tried_keeps_no_service_from_starting_and_leaves_the_words_in_doubt() -> Result<()> {
    let harbour = Harbour::new().await?;
    let folder = harbour.paths().search_dir();
    std::fs::create_dir_all(harbour.paths().data_dir)?;
    std::fs::write(&folder, "no folder")?;
    let lanterns = harbour.task("Count the lanterns").await?;
    let search = harbour.search();
    harbour.keeps(&search, harbour.reads_as_the_daemon());
    stand(&search, (WordsLevel::NotOpenYet, Some(WhyNotLevel::Failed))).await;
    std::fs::remove_file(&folder)?;
    stand(&search, IN_DOUBT).await;
    found(&harbour, "lanterns", [lanterns]).await;
    Ok(())
}
