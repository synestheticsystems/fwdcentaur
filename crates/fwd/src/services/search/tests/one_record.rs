//! What cannot be read, or is refused, for itself alone.

use super::*;

/// A daemon before left the task's words and its vector. Its title has changed since, and the change cannot be read, or
/// its write is refused.
#[tokio::test(flavor = "multi_thread")]
async fn a_record_that_cannot_be_taken_in_keeps_what_is_held_of_it_and_brings_no_sweep() -> Result<()> {
    for is_refused in [false, true] {
        let harbour = Harbour::new().await?;
        let lanterns = harbour.task("Count the lanterns").await?;
        harbour.holds_vectors(&model("counts", 1), &[(lanterns, "Count the lanterns")])?;
        let before = harbour.search();
        harbour.keeps(&before, harbour.reads_as_the_daemon());
        stand(&before, CURRENT).await;
        drop(before);
        harbour.is_let_go().await;
        let vectors = harbour.vectors()?;
        assert_eq!(vectors.len(), 1);

        harbour.holds(&lacking("gone"))?;
        retitle(&harbour.alpha, lanterns, "Count the lamps").await?;
        let nets = harbour.task("Mend the nets").await?;
        let another = Connection::open(harbour.paths().search_words_path())?;
        if is_refused {
            another.execute_batch(&format!(
                "CREATE TRIGGER refused BEFORE INSERT ON record WHEN NEW.id = '{}'
                 BEGIN SELECT RAISE(ABORT, 'refused by a test'); END",
                lanterns.to_base64()
            ))?;
        }
        let (search, is_mended) = (harbour.search(), Gate::default());
        let mended = is_mended.clone();
        let reads =
            harbour.reads_or(Fails::ForItself, move |read| read.id != lanterns || is_refused || mended.is_open());
        let seen = Arc::clone(&reads.seen);
        harbour.keeps(&search, reads);
        let read = Seen::Read(SearchedId { of: Tasks, id: lanterns });
        until("it is tried again and again", || how_often(&seen, read) >= 4).await;
        assert_eq!((words(&search), search.stands().words.unreadable), (CURRENT, 1), "refused: {is_refused}");
        assert_eq!(harbour.holding("lanterns")?, in_order([lanterns]), "its words stand, and what is gone does not");
        assert_eq!(harbour.holding("nets")?, in_order([nets]));
        assert_eq!((harbour.vectors()?, sweeps(&seen)), (vectors, 1));

        is_mended.open();
        if is_refused {
            another.execute_batch("DROP TRIGGER refused")?;
        }
        found(&harbour, "lamps", [lanterns]).await;
        unreadable(&search, 0).await;
        assert_eq!(sweeps(&seen), 1, "it was the next try that took it in");
    }
    Ok(())
}

/// As many fail as a round takes, and the pause before they are tried again does not end.
#[tokio::test(flavor = "multi_thread")]
async fn a_rounds_worth_that_fails_holds_no_change_up_and_a_new_change_of_one_is_tried_with_the_others() -> Result<()> {
    let harbour = Harbour::new().await?;
    let mut failing = Vec::new();
    for _ in 0..IDS_IN_A_ROUND {
        failing.push(harbour.task("Count the lanterns").await?);
    }
    let (search, is_mended) = (harbour.search(), Gate::default());
    search.heard.hears(Tasks, failing.iter().copied(), false, 1);
    let (fail, mended) = (failing.clone(), is_mended.clone());
    let reads = harbour.reads_or(Fails::ForItself, move |read| !fail.contains(&read.id) || mended.is_open());
    harbour.keeps_within(Bounds { failed_ids: (HOUR, HOUR), ..bounds() }, &search, reads);
    stand(&search, CURRENT).await;
    assert_eq!(search.stands().words.unreadable, IDS_IN_A_ROUND);
    let nets = harbour.task("Mend the nets").await?;
    found(&harbour, "nets", [nets]).await;

    is_mended.open();
    retitle(&harbour.alpha, failing[0], "Count the lamps").await?;
    found(&harbour, "lamps", [failing[0]]).await;
    unreadable(&search, IDS_IN_A_ROUND - 1).await;
    Ok(())
}
