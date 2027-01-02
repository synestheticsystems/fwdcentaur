//! A write of the file of words that fails while the daemon runs is made good with no restart.

use crate::hosted::Hosted;
use crate::{holding, in_order, ines, retitle, task};
use anyhow::Result;
use fwd_core::search_contract::health::words_state::{WhyNotLevel, WordsLevel};

/// Another process holds the file for longer than a write waits for it.
#[tokio::test]
async fn a_write_that_the_file_fails_puts_the_words_behind_until_it_can_be_written_again() -> Result<()> {
    let hosted = Hosted::new()?;
    let client = hosted.client(&hosted.alpha).await?;
    let ines = ines(&client.graph).await?;
    hosted.is_current().await?;

    let another = hosted.words()?;
    another.execute_batch("BEGIN IMMEDIATE")?;
    let count = task(&client.graph, ines, "Count the lanterns").await?;
    hosted.stands(WordsLevel::Behind, Some(WhyNotLevel::Failed)).await?;
    let light = task(&client.graph, ines, "Light the lanterns").await?;
    assert_eq!(hosted.select(&holding("lanterns"))?, [] as [String; 0]);
    another.execute_batch("ROLLBACK")?;

    hosted.comes_to_hold("both", &holding("lanterns"), &in_order([count, light])).await?;
    assert_eq!(hosted.is_current().await?.words.unreadable, 0, "no record was at fault");
    drop(client);
    hosted.stop().await
}

#[tokio::test]
async fn a_write_that_is_refused_for_its_record_keeps_no_other_back_and_is_made_once_it_can_be() -> Result<()> {
    let hosted = Hosted::new()?;
    let client = hosted.client(&hosted.alpha).await?;
    let graph = &client.graph;
    let ines = ines(graph).await?;
    let (refused, other) = (task(graph, ines, "Count the lanterns").await?, task(graph, ines, "Mend the nets").await?);
    hosted.comes_to_hold("both", "SELECT id FROM record", &in_order([refused, other])).await?;
    hosted.is_current().await?;

    let another = hosted.words()?;
    another.execute_batch(&format!(
        "CREATE TRIGGER refused BEFORE INSERT ON record WHEN NEW.id = '{}'
         BEGIN SELECT RAISE(ABORT, 'refused by a test'); END",
        refused.to_base64()
    ))?;
    retitle(graph, refused, "Count the lamps").await?;
    retitle(graph, other, "Mend the lamps").await?;
    hosted.comes_to_hold("the other's change", &holding("lamps"), &in_order([other])).await?;
    hosted.cannot_take_in(1).await?;
    assert_eq!(hosted.select(&holding("lanterns"))?, in_order([refused]), "what was held of it stands");

    another.execute_batch("DROP TRIGGER refused")?;
    hosted.comes_to_hold("the one that was refused", &holding("lamps"), &in_order([refused, other])).await?;
    hosted.cannot_take_in(0).await?;
    drop(client);
    hosted.stop().await
}
