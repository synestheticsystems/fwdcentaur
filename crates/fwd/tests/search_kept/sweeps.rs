//! What a sweep does at a start and once many titles were edited.

use crate::hosted::{Hosted, MINUTE};
use crate::{holding, ines, retitle, task};
use anyhow::Result;
use fwd_core::model::RelationKind;
use fwd_core::ops;
use fwd_core::search_contract::health::search_health::{TableLevel, TableState};
use rusqlite::Connection;
use std::time::{Duration, Instant};

/// Nothing of a record or a relation can be written as the daemon starts again. Had it to write one, that would be
/// refused and counted.
#[tokio::test]
async fn a_second_start_over_level_files_writes_nothing_of_any_record() -> Result<()> {
    let hosted = Hosted::new()?;
    let client = hosted.client(&hosted.alpha).await?;
    let ines = ines(&client.graph).await?;
    let lanterns = task(&client.graph, ines, "Count the lanterns").await?;
    let nets = task(&client.graph, ines, "Mend the nets").await?;
    let via = serde_json::json!({});
    ops::link(&client.graph, ines, RelationKind::RelatesTo, lanterns, nets, None, false, via).await?;
    hosted.comes_to_hold("the last to be made", "SELECT count(*) || '' FROM relation_seen", &["1".into()]).await?;
    let first = hosted.is_current().await?;
    assert_eq!(first.vectors, TableState { level: TableLevel::Open, reason: None });
    assert_eq!((first.embedder, first.vector_index), (None, None), "this build holds neither");
    drop(client);
    hosted.stop().await?;

    let file = Connection::open(hosted.paths.search_words_path())?;
    for table in ["record", "tie", "replacement", "relation_seen"] {
        for write in ["INSERT", "UPDATE", "DELETE"] {
            file.execute_batch(&format!(
                "CREATE TRIGGER no_{write}_{table} BEFORE {write} ON {table}
                 BEGIN SELECT RAISE(ABORT, 'refused by a test'); END"
            ))?;
        }
    }
    drop(file);
    let keeper = hosted.select("SELECT instance_id FROM keeper")?;
    drop(hosted.client(&hosted.alpha).await?);
    let words = hosted.is_current().await?.words;
    assert_eq!(words.unreadable, 0, "nothing was refused");
    assert!(words.last_level_ms.is_some());
    assert_ne!(hosted.select("SELECT instance_id FROM keeper")?, keeper, "the daemon that keeps it has named itself");

    // How long a start takes for search, and over how much, is read from the log.
    for (records, rows) in
        [("messages", 0), ("tasks", 2), ("relations", 1), ("decisions", 0), ("scopes", 0), ("intentions", 0)]
    {
        let holds = format!("the standing query of {records} holds its rows, {rows} of them");
        assert!(hosted.logged(&holds)? >= 1, "{holds}");
    }
    assert_eq!(hosted.logged("search goes over the store, for the start")?, 2, "once as each start begins");
    hosted.stop().await
}

/// With this few records the words have drifted at the twentieth edit, which is the last, so none stays that no sweep
/// makes good.
#[tokio::test]
async fn enough_edits_have_the_words_filled_again_while_the_daemon_runs() -> Result<()> {
    let hosted = Hosted::new()?;
    let client = hosted.client(&hosted.alpha).await?;
    let ines = ines(&client.graph).await?;
    let mut tasks = Vec::new();
    for _ in 0..12 {
        tasks.push(task(&client.graph, ines, "Count the lanterns").await?);
    }
    hosted.is_current().await?;
    hosted.comes_to_hold("all of them", "SELECT count(*) || '' FROM record", &["12".into()]).await?;

    let mut edited: Vec<String> = tasks[..10].iter().map(|id| id.to_base64()).collect();
    edited.sort();
    for word in ["oars", "lamps"] {
        for id in &tasks[..10] {
            retitle(&client.graph, *id, &format!("Count the {word}")).await?;
        }
        hosted.comes_to_hold("the edits", &holding(word), &edited).await?;
    }
    let deadline = Instant::now() + MINUTE;
    while hosted.sweeps()? < 2 || hosted.select("SELECT rows_gone || '' FROM words_drift")? != ["0"] {
        assert!(Instant::now() < deadline, "a sweep fills the words again");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(hosted.select(&holding("lamps"))?, edited);
    assert_eq!(hosted.select(&holding("lanterns"))?.len(), 2);
    drop(client);
    hosted.stop().await
}
