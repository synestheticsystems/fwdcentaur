//! What a daemon that is killed leaves half done is made good by the next one.

use crate::hosted::{has_a_write_go_on, until, Hosted};
use crate::{ines, task};
use ankurah::EntityId;
use anyhow::Result;
use fwd_core::model::{MessagePriority, MessageRouting, MessageStatus, PlacementView};
use fwd_core::ops::{self, MessageContext};
use fwd_core::search_contract::modules::embedded_text::EmbeddedText;
use fwd_core::task_move::{self, Destination, MoveLock};
use fwd_search::{SearchIndex, SearchedKind};
use rusqlite::Connection;

const HAS_ENDED: &str = "SELECT has_ended || '' FROM first_filling";

#[tokio::test]
async fn a_first_filling_that_is_killed_is_ended_by_the_next_start() -> Result<()> {
    const TASKS: usize = 320;
    const WRITTEN: usize = TASKS / 2;
    let hosted = Hosted::new()?;
    let client = hosted.client(&hosted.alpha).await?;
    let ines = ines(&client.graph).await?;
    for _ in 0..TASKS {
        task(&client.graph, ines, "Count the lanterns").await?;
    }
    drop(client);
    hosted.stop().await?;
    hosted.loses(&hosted.paths.search_words_path())?;
    drop(SearchIndex::open(&hosted.paths.search_words_path())?);
    let words = hosted.words()?;
    has_a_write_go_on(&words, "INSERT", &format!("(SELECT count(*) FROM record) > {WRITTEN}"))?;

    drop(hosted.client(&hosted.alpha).await?);
    let held = "SELECT id FROM record";
    until("the filling comes half way", || Ok(hosted.select(held)?.len() == WRITTEN)).await?;
    hosted.kill().await?;
    assert_eq!((hosted.select(held)?.len(), hosted.select(HAS_ENDED)?), (WRITTEN, vec!["0".to_owned()]));

    words.execute_batch("DROP TRIGGER goes_on")?;
    drop(hosted.client(&hosted.alpha).await?);
    hosted.is_current().await?;
    assert_eq!((hosted.select(held)?.len(), hosted.select(HAS_ENDED)?), (TASKS, vec!["1".to_owned()]));
    hosted.stop().await
}

/// The words are written first and the table of vectors after them. Another process holds the table here, so that the
/// daemon is killed between the two. The next one finds the words as they should be.
#[tokio::test]
async fn a_kill_between_the_words_and_the_table_leaves_a_table_that_the_next_start_brings_level() -> Result<()> {
    let hosted = Hosted::new()?;
    let client = hosted.client(&hosted.alpha).await?;
    let graph = &client.graph;
    let ines = ines(graph).await?;
    let moves = task(graph, ines, "Count the lanterns").await?;
    let stays = task(graph, ines, "Mend the nets").await?;
    let on_the_task = MessageContext { task_id: Some(stays), ..Default::default() };
    let goes = ops::post_message(graph, ines, "Seven nets", MessagePriority::Next, on_the_task).await?;
    hosted.comes_to_hold("all three", "SELECT count(*) || '' FROM record", &["3".into()]).await?;
    let (alpha, beta) = (graph.record(), hosted.client(&hosted.beta).await?.graph.record());
    drop(client);
    hosted.stop().await?;
    hosted.holds_vectors(
        alpha,
        &[
            (moves, SearchedKind::Task, EmbeddedText::of("Count the lanterns", "")),
            (stays, SearchedKind::Task, EmbeddedText::of("Mend the nets", "")),
            (goes, SearchedKind::Comment, EmbeddedText::of("", "Seven nets")),
        ],
    )?;
    let table = |rows: &[(EntityId, EntityId)]| {
        let mut rows: Vec<String> =
            rows.iter().map(|(id, project)| format!("{} of {}", id.to_base64(), project.to_base64())).collect();
        rows.sort();
        rows
    };
    let all_three = table(&[(moves, alpha), (stays, alpha), (goes, alpha)]);

    let client = hosted.client(&hosted.alpha).await?;
    hosted.is_current().await?;
    assert_eq!(hosted.vectors()?, all_three);
    let another = hosted.holds_the_table()?;
    let placement: PlacementView = client.graph.get(goes).await?;
    let trx = client.graph.begin();
    trx.edit_part::<MessageRouting>(&placement).await?.status()?.set(&MessageStatus::Deleted)?;
    trx.commit().await?;
    let is_held = format!("SELECT count(*) || '' FROM record WHERE id = '{}'", goes.to_base64());
    hosted.comes_to_hold("the words lose the message", &is_held, &["0".into()]).await?;
    hosted.kill().await?;
    drop((another, client));
    assert_eq!(hosted.vectors()?, all_three, "the table was not come to");

    let client = hosted.client(&hosted.alpha).await?;
    hosted.is_current().await?;
    assert_eq!(hosted.vectors()?, table(&[(moves, alpha), (stays, alpha)]));
    let another = hosted.holds_the_table()?;
    let lock = MoveLock::take(&hosted.paths, || panic!("no other move holds the lock")).await?;
    let to_beta = Destination::named(&client.graph, "beta", None).await?;
    task_move::place(&client.graph, &[moves], to_beta, lock).await?.make(&client.graph, ines, None).await?;
    let project = format!("SELECT project FROM record WHERE id = '{}'", moves.to_base64());
    hosted.comes_to_hold("the words have the move", &project, &[beta.to_base64()]).await?;
    hosted.kill().await?;
    drop((another, client));
    assert_eq!(hosted.vectors()?, table(&[(moves, alpha), (stays, alpha)]), "the table was not come to");

    drop(hosted.client(&hosted.alpha).await?);
    hosted.is_current().await?;
    assert_eq!(hosted.vectors()?, table(&[(moves, beta), (stays, alpha)]));
    hosted.stop().await
}

impl Hosted {
    /// The table of vectors with its lock for writing taken, until this is dropped.
    fn holds_the_table(&self) -> Result<Connection> {
        let table = Connection::open(self.paths.search_vectors_path())?;
        table.execute_batch("BEGIN IMMEDIATE")?;
        Ok(table)
    }
}
