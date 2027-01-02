//! A search while the words of the search index are not level with the store, or hold less than there is: it is answered,
//! says so first, and where it finds nothing it says at the end that this does not mean that there is nothing. By the
//! command and by the tool alike.

use crate::codex_thread::Thread;
use crate::hosted::{has_a_write_go_on, Hosted};
use crate::tool::Endpoint;
use crate::{found, ran, task, Ran};
use ankurah_commons::records::Title;
use anyhow::{ensure, Context, Result};
use fwd_core::daemon;
use fwd_core::model::TaskView;
use fwd_core::search_contract::health::words_state::{WhyNotLevel, WordsLevel};
use fwd_search::SearchIndex;
use serde_json::json;

/// What an answer that found nothing ends with where the index is not level, and then when to search again.
const NOT_LEVEL: &str = "fwd: nothing was found, but the search index is not level with the store, so do not take it that there is nothing; search again ";

/// The lines of the answers to `query`, by the command and by the tool.
async fn answers_to(hosted: &Hosted, endpoint: &Endpoint, query: &str) -> Result<[Vec<String>; 2]> {
    let Ran { code, printed, said } = ran(hosted, "text", &[query])?;
    ensure!(code == Some(0), "{query} ends with {code:?}: {said}");
    let by_the_tool = endpoint.searches(&Thread::top("t-quay"), json!({ "query": query })).await?;
    Ok([printed.lines().map(str::to_owned).collect(), by_the_tool])
}

/// Holds that `query` finds nothing, and that the answer says `first` and ends with `last`.
async fn finds_nothing(hosted: &Hosted, endpoint: &Endpoint, query: &str, first: &str, last: &str) -> Result<()> {
    for lines in answers_to(hosted, endpoint, query).await? {
        assert_eq!(lines.len(), 2, "{lines:#?}");
        assert!(lines[0].starts_with("0 of 0 in alpha") && lines[0].contains(first), "{lines:#?}");
        assert_eq!(lines[1], last);
    }
    Ok(())
}

/// Holds that `query` finds the record that reads `title`, and that the answer says `first`.
async fn finds(hosted: &Hosted, endpoint: &Endpoint, query: &str, title: &str, first: &str) -> Result<()> {
    for lines in answers_to(hosted, endpoint, query).await? {
        assert!(lines[0].starts_with("1 of 1 in alpha") && lines[0].contains(first), "{lines:#?}");
        assert!(lines.len() == 2 && lines[1].ends_with(title), "{lines:#?}");
    }
    Ok(())
}

/// Holds that `query` finds nothing and that nothing more is said, since the words hold all there is.
async fn finds_that_there_is_nothing(hosted: &Hosted, endpoint: &Endpoint, query: &str) -> Result<()> {
    hosted.is_current().await?;
    for lines in answers_to(hosted, endpoint, query).await? {
        assert!(lines.len() == 1 && lines[0].starts_with("0 of 0 in alpha"), "{lines:#?}");
        assert!(!lines[0].contains("the search index"), "{lines:#?}");
    }
    Ok(())
}

/// Another process holds the folder as the daemon starts, which may have written there what the daemon never heard of.
#[tokio::test(flavor = "multi_thread")]
async fn after_a_folder_that_was_held_a_search_says_that_only_a_new_start_makes_it_level() -> Result<()> {
    let hosted = Hosted::new()?;
    std::fs::create_dir_all(hosted.paths.search_dir())?;
    let held = daemon::try_lock(&hosted.paths.search_lock())?.context("the folder is free")?;
    let client = hosted.client(&hosted.alpha).await?;
    task(&client.graph, "Count the lanterns").await?;
    hosted.stands(WordsLevel::NotOpenYet, Some(WhyNotLevel::FolderHeld)).await?;
    let Ran { code, printed, said } = ran(&hosted, "text", &["lanterns"])?;
    assert_eq!((code, printed.as_str()), (Some(1), ""));
    let no_index = "the daemon has no search index open: another process holds the folder it is kept in. Its log, ";
    assert!(said.contains(no_index), "{said}");

    drop(held);
    hosted.stands(WordsLevel::Behind, Some(WhyNotLevel::ViewInDoubt)).await?;
    found(&hosted, &["lanterns"], "Count the lanterns").await?;
    let endpoint = Endpoint::of(&hosted).await?;
    let behind =
        "the daemon cannot be sure that it sees every record, and brings the index level when it is next started";
    finds(&hosted, &endpoint, "lanterns", "Count the lanterns", behind).await?;
    finds_nothing(&hosted, &endpoint, "anchors", behind, &format!("{NOT_LEVEL}when the daemon has been started again"))
        .await?;
    drop((endpoint, client));
    hosted.stop().await?;

    drop(hosted.client(&hosted.alpha).await?);
    hosted.is_current().await?;
    let endpoint = Endpoint::of(&hosted).await?;
    finds_that_there_is_nothing(&hosted, &endpoint, "anchors").await?;
    drop(endpoint);
    hosted.stop().await
}

/// Another process writes the file for longer than the daemon's write waits for it.
#[tokio::test(flavor = "multi_thread")]
async fn while_the_daemon_cannot_write_its_index_a_search_says_that_it_is_behind_and_since_when() -> Result<()> {
    let hosted = Hosted::new()?;
    let client = hosted.client(&hosted.alpha).await?;
    task(&client.graph, "Count the lanterns").await?;
    found(&hosted, &["lanterns"], "Count the lanterns").await?;
    hosted.is_current().await?;
    let endpoint = Endpoint::of(&hosted).await?;

    let another = hosted.words()?;
    another.execute_batch("BEGIN IMMEDIATE")?;
    task(&client.graph, "Mend the nets").await?;
    hosted.stands(WordsLevel::Behind, Some(WhyNotLevel::Failed)).await?;
    let behind =
        "; the search index is behind the store, since reading or writing it failed, and was last level with it at ";
    finds(&hosted, &endpoint, "lanterns", "Count the lanterns", behind).await?;
    finds_nothing(&hosted, &endpoint, "nets", behind, &format!("{NOT_LEVEL}later")).await?;

    another.execute_batch("ROLLBACK")?;
    found(&hosted, &["nets"], "Mend the nets").await?;
    finds_that_there_is_nothing(&hosted, &endpoint, "anchors").await?;
    drop((endpoint, client));
    hosted.stop().await
}

/// The file refuses what one record says now, and so keeps what it said before.
#[tokio::test(flavor = "multi_thread")]
async fn while_one_record_cannot_be_taken_in_a_search_that_finds_nothing_does_not_say_that_there_is_nothing(
) -> Result<()> {
    let hosted = Hosted::new()?;
    let client = hosted.client(&hosted.alpha).await?;
    let graph = &client.graph;
    let refused = task(graph, "Count the lanterns").await?;
    found(&hosted, &["lanterns"], "Count the lanterns").await?;
    hosted.is_current().await?;
    let endpoint = Endpoint::of(&hosted).await?;

    let another = hosted.words()?;
    another.execute_batch(&format!(
        "CREATE TRIGGER refused BEFORE INSERT ON record WHEN NEW.id = '{}'
         BEGIN SELECT RAISE(ABORT, 'refused by a test'); END",
        refused.to_base64()
    ))?;
    let view: TaskView = graph.get(refused).await?;
    let trx = graph.begin();
    trx.edit_part::<Title>(&view).await?.title()?.set(&"Count the lamps".to_string())?;
    trx.commit().await?;
    hosted.cannot_take_in(1).await?;
    let unreadable = "; 1 record or tie of the store could not be read for search; words only";
    finds(&hosted, &endpoint, "lanterns", "Count the lamps", unreadable).await?;
    let last = "fwd: nothing was found, but 1 record or tie of the store could not be read for search, so do not take it that there is nothing";
    finds_nothing(&hosted, &endpoint, "lamps", unreadable, last).await?;

    another.execute_batch("DROP TRIGGER refused")?;
    found(&hosted, &["lamps"], "Count the lamps").await?;
    hosted.cannot_take_in(0).await?;
    finds_that_there_is_nothing(&hosted, &endpoint, "anchors").await?;
    drop((endpoint, client));
    hosted.stop().await
}

/// The daemon fills an index that was never filled, and one write of it goes on for minutes.
#[tokio::test(flavor = "multi_thread")]
async fn a_search_while_the_index_is_filled_for_the_first_time_is_told_so() -> Result<()> {
    const TASKS: usize = 120;
    // The write that goes on multiplies the rows that are there, so it needs a hundred of them.
    const WRITTEN: usize = 101;
    let hosted = Hosted::new()?;
    let client = hosted.client(&hosted.alpha).await?;
    for _ in 0..TASKS {
        task(&client.graph, "Count the lanterns").await?;
    }
    drop(client);
    hosted.stop().await?;
    hosted.loses(&hosted.paths.search_words_path())?;
    drop(SearchIndex::open(&hosted.paths.search_words_path())?);
    has_a_write_go_on(&hosted.words()?, "INSERT", &format!("(SELECT count(*) FROM record) > {WRITTEN}"))?;

    drop(hosted.client(&hosted.alpha).await?);
    let written = [WRITTEN.to_string()];
    hosted.comes_to_hold("the first of them", "SELECT count(*) || '' FROM record", &written).await?;
    let endpoint = Endpoint::of(&hosted).await?;
    let filling = "; the search index is still being filled for the first time, so records may be missing; ";
    for lines in answers_to(&hosted, &endpoint, "lanterns").await? {
        assert!(lines[0].starts_with("6 of at least 50 in alpha") && lines[0].contains(filling), "{lines:#?}");
    }
    finds_nothing(&hosted, &endpoint, "anchors", filling, &format!("{NOT_LEVEL}later")).await?;
    assert_eq!(hosted.search().await?.words.level, WordsLevel::CatchingUp);
    drop(endpoint);
    hosted.stop().await
}
