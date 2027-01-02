use super::*;
use crate::search::made_up::once_called;
use crate::search_records::made_up::two::{two, two_over};
use crate::search_records::made_up::ScratchIndex;
use ankurah::EntityId;
use ankurah_storage_sqlite::SqliteStorageEngine;
use fwd_core::ops::{self, CreateTask};
use fwd_core::search_contract::health::words_state::{WordsLevel, WordsState};
use fwd_core::search_contract::likeness::LikenessOff;
use fwd_search::search::searcher::Searcher;
use fwd_search::search::{KeptWords, SearchOptions};
use fwd_search::Keeper;

async fn task(graph: &ProjectGraph, by: EntityId, title: &str) -> Result<EntityId> {
    ops::create_task(graph, by, CreateTask { title: title.into(), ..Default::default() }).await
}

/// The records that a search of `scratch` from `graph`'s project, in every one, finds for `query`, in order.
async fn found(graph: &ProjectGraph, scratch: &ScratchIndex, query: &str) -> Result<Vec<String>> {
    let formerly = formerly(graph, query).await?;
    let formerly: Vec<(&str, &str)> = formerly.iter().map(|(start, record)| (&**start, &**record)).collect();
    let keeper = scratch.index.keeper()?.expect("it names its keeper");
    let state = WordsState { level: WordsLevel::Current, reason: None, last_level_ms: None, unreadable: 0 };
    let project = graph.record().to_base64();
    let searcher = Searcher { project: &project, scopes: &[], session: None };
    let (kept, options) =
        (KeptWords { keeper: &keeper, state: &state }, SearchOptions { every_project: true, ..Default::default() });
    let index = scratch.opened_to_search()?;
    let answer = index.search(query, &formerly, &kept, &searcher, &options, |_| Err(LikenessOff::NoEmbedder))?;
    Ok(answer.lines.into_iter().map(|line| line.record).collect())
}

async fn filled(graphs: &[&ProjectGraph]) -> Result<ScratchIndex> {
    let mut scratch = ScratchIndex::filled_from(graphs).await?;
    scratch.index.name_keeper(&Keeper { instance_id: "the-daemon-of-this-test".into() })?;
    Ok(scratch)
}

#[tokio::test]
async fn a_query_that_names_a_former_id_finds_the_record_of_any_project_that_had_it() -> Result<()> {
    let w = two().await?;
    let (sails, ropes) = (task(&w.alpha, w.ines, "Mend the sails").await?, task(&w.beta, w.omar, "Coil a rope").await?);
    once_called(&w.alpha, sails, "aZ-9_bQ7").await?;
    once_called(&w.beta, ropes, "Zp41hWaa").await?;
    let scratch = filled(&[&w.alpha, &w.beta]).await?;
    let query = "What became of aZ-9_bQ7 and of Zp41hWaa?";
    assert_eq!(
        formerly(&w.alpha, query).await?,
        [("aZ-9_bQ7".to_owned(), sails.to_base64()), ("Zp41hWaa".to_owned(), ropes.to_base64())],
        "in the order of the query"
    );
    assert_eq!(found(&w.alpha, &scratch, query).await?, [sails.to_base64(), ropes.to_base64()]);
    assert_eq!(found(&w.alpha, &scratch, "aZ-9_b").await?, [sails.to_base64()], "by the start of it");
    Ok(())
}

#[tokio::test]
async fn a_start_of_several_records_former_ids_names_none_and_two_of_one_record_name_that_one() -> Result<()> {
    let w = two().await?;
    let (sails, ropes) = (task(&w.alpha, w.ines, "Mend the sails").await?, task(&w.beta, w.omar, "Coil a rope").await?);
    once_called(&w.alpha, sails, "aZ-9_bQ7").await?;
    once_called(&w.beta, ropes, "aZ-9_bXX").await?;
    once_called(&w.alpha, sails, "Zp41hWaa").await?;
    once_called(&w.alpha, sails, "Zp41hWbb").await?;
    let scratch = filled(&[&w.alpha, &w.beta]).await?;
    assert_eq!(formerly(&w.alpha, "aZ-9_b").await?, []);
    assert_eq!(found(&w.alpha, &scratch, "aZ-9_b").await?, [] as [String; 0]);
    assert_eq!(found(&w.alpha, &scratch, "aZ-9_bX").await?, [ropes.to_base64()], "a longer one tells them apart");
    assert_eq!(found(&w.alpha, &scratch, "Zp41hW").await?, [sails.to_base64()]);
    Ok(())
}

/// `ladder` has the length and the letters of the start of an id, and no record had one that starts so.
#[tokio::test]
async fn a_query_with_an_ordinary_word_of_six_letters_is_searched_as_ever() -> Result<()> {
    let w = two().await?;
    let ladder = task(&w.alpha, w.ines, "Paint the ladder").await?;
    let scratch = filled(&[&w.alpha]).await?;
    assert_eq!(starts_of_ids("the ladder"), ["ladder"], "it may start an id");
    assert_eq!(formerly(&w.alpha, "the ladder").await?, []);
    assert_eq!(found(&w.alpha, &scratch, "the ladder").await?, [ladder.to_base64()]);
    Ok(())
}

#[tokio::test]
async fn a_read_of_the_former_ids_that_fails_is_an_error_and_not_a_word_that_names_nothing() -> Result<()> {
    let store = SqliteStorageEngine::open_in_memory().await?;
    let pool = store.pool().clone();
    let w = two_over(store).await?;
    once_called(&w.alpha, task(&w.alpha, w.ines, "Mend the sails").await?, "aZ-9_bQ7").await?;
    assert_eq!(formerly(&w.alpha, "aZ-9_bQ7").await?.len(), 1);

    // A table that is not there would be read as one with no rows, so each fails at its first row.
    let conn = pool.get().await?;
    conn.with_connection(|conn| {
        let tables: Vec<String> = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'")?
            .query_map([], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        for table in tables {
            conn.execute_batch(&format!(
                "ALTER TABLE \"{table}\" RENAME TO \"{table} of before\";
                 CREATE VIEW \"{table}\" AS SELECT * FROM \"{table} of before\" WHERE json_extract('no json', '$')"
            ))?;
        }
        Ok(())
    })
    .await?;
    drop(conn);
    let error = formerly(&w.alpha, "aZ-9_bQ7").await.expect_err("no row is read");
    assert_eq!(error.to_string(), "the former ids that a word of the query may start could not be read");
    Ok(())
}
