//! Words that have drifted, and what keeps a sweep from making that good.

use super::*;
use fwd_core::model::RelationKind;
use fwd_search::keeping::search_index::handed_in::sweep::{DRIFT_ALLOWED, LEAST_DRIFT};

/// On a store this small the least count alone says when the words have drifted.
fn drifts_soon() -> Bounds {
    Bounds { drift_allowed: DRIFT_ALLOWED, ..bounds() }
}

/// Gives `task` `times` titles one after the other, each once the one before is found, so that each has its words
/// written.
async fn edit(harbour: &Harbour, task: EntityId, times: u32) -> Result<()> {
    for n in 0..times {
        let word = format!("oar{n}");
        retitle(&harbour.alpha, task, &word).await?;
        found(harbour, &word, [task]).await;
    }
    Ok(())
}

/// How many rows of the words are gone since they were last filled.
fn rows_gone(harbour: &Harbour) -> Result<u32> {
    let file = Connection::open(harbour.paths().search_words_path())?;
    Ok(file.query_row("SELECT rows_gone FROM words_drift", [], |row| row.get(0))?)
}

/// What keeps a sweep from filling the words again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Keeps {
    /// A record that cannot be read.
    Unread,
    /// One that is read no more, since it stopped the worker twice.
    GivenUp,
    /// Nothing may be taken for gone.
    Doubt,
}

#[tokio::test(flavor = "multi_thread")]
async fn no_sweep_runs_for_drift_while_it_would_leave_the_words_as_they_are() -> Result<()> {
    for keeps in [Keeps::Unread, Keeps::GivenUp, Keeps::Doubt] {
        let harbour = Harbour::new().await?;
        let (lanterns, nets) = (harbour.task("Count the lanterns").await?, harbour.task("Mend the nets").await?);
        let (search, is_mended) = (harbour.search(), Gate::default());
        let mended = is_mended.clone();
        let (fails, stands) = match keeps {
            Keeps::Unread => (Fails::ForItself, CURRENT),
            Keeps::GivenUp => (Fails::Panics, CURRENT),
            Keeps::Doubt => {
                search.heard.loses_rows(Tasks);
                is_mended.open();
                (Fails::ForItself, (WordsLevel::Behind, Some(WhyNotLevel::ViewInDoubt)))
            }
        };
        let reads = harbour.reads_or(fails, move |read| read.id != lanterns || mended.is_open());
        let seen = Arc::clone(&reads.seen);
        harbour.keeps_within(drifts_soon(), &search, reads);
        stand(&search, stands).await;
        until("the first sweep walks", || sweeps(&seen) > 0).await;
        let before = sweeps(&seen);
        // Two more than it takes: a sweep that the words brought would have begun before the last is found.
        edit(&harbour, nets, LEAST_DRIFT + 2).await?;
        assert_eq!(sweeps(&seen), before, "{keeps:?}");

        if keeps != Keeps::Doubt {
            is_mended.open();
            retitle(&harbour.alpha, lanterns, "Count the lamps").await?;
            until("a sweep comes once the record is read", || sweeps(&seen) > before).await;
            // The record's new title may be written after that sweep, and is one more.
            until("the words are filled again", || rows_gone(&harbour).is_ok_and(|gone| gone < LEAST_DRIFT)).await;
        }
    }
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_relation_that_cannot_be_taken_in_keeps_no_sweep_from_running_for_drift() -> Result<()> {
    let harbour = Harbour::new().await?;
    let (lanterns, nets) = (harbour.task("Count the lanterns").await?, harbour.task("Mend the nets").await?);
    let via = serde_json::json!({});
    ops::link(&harbour.alpha, harbour.ines, RelationKind::RelatesTo, nets, lanterns, None, false, via).await?;
    let search = harbour.search();
    let reads = harbour.reads_or(Fails::ForItself, |read| read.of != SearchedQuery::Relations);
    let seen = Arc::clone(&reads.seen);
    harbour.keeps_within(drifts_soon(), &search, reads);
    stand(&search, CURRENT).await;
    assert_eq!((search.stands().words.unreadable, sweeps(&seen)), (1, 1));
    edit(&harbour, nets, LEAST_DRIFT).await?;
    until("a sweep runs for drift", || sweeps(&seen) == 2).await;
    until("the words are filled again", || rows_gone(&harbour).is_ok_and(|gone| gone < LEAST_DRIFT)).await;
    edit(&harbour, nets, 2).await?;
    assert_eq!((search.stands().words.unreadable, sweeps(&seen)), (1, 2), "one was enough");
    Ok(())
}

/// The pause before the record is tried again does not end, so the sweep alone can read it. That one is owed for a set
/// that passed its limit.
#[tokio::test(flavor = "multi_thread")]
async fn what_had_failed_and_is_met_well_by_a_sweep_no_longer_keeps_one_from_running_for_drift() -> Result<()> {
    let harbour = Harbour::new().await?;
    let (lanterns, nets) = (harbour.task("Count the lanterns").await?, harbour.task("Mend the nets").await?);
    let (search, is_mended) = (harbour.search(), Gate::default());
    let mended = is_mended.clone();
    let reads = harbour.reads_or(Fails::ForItself, move |read| read.id != lanterns || mended.is_open());
    let seen = Arc::clone(&reads.seen);
    harbour.keeps_within(Bounds { failed_ids: (HOUR, HOUR), ..drifts_soon() }, &search, reads);
    stand(&search, CURRENT).await;
    assert_eq!((search.stands().words.unreadable, sweeps(&seen)), (1, 1));

    is_mended.open();
    search.heard.hears(Tasks, (0..=LONGEST_SET).map(|_| EntityId::random()), false, 1);
    unreadable(&search, 0).await;
    assert_eq!((harbour.holding("lanterns")?, sweeps(&seen)), (in_order([lanterns]), 2));
    edit(&harbour, nets, LEAST_DRIFT).await?;
    until("a sweep runs for drift", || sweeps(&seen) == 3).await;
    Ok(())
}
