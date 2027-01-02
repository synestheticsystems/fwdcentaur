//! What is told of the words while a sweep walks, which the worker itself tells nothing of until it has ended.

use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

/// How many sweeps may walk. One more waits as it begins.
#[derive(Clone, Default)]
struct MayWalk(Arc<AtomicUsize>);

impl MayWalk {
    fn one_more(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }

    /// Has each sweep that reads through `reads` wait until it may walk.
    fn holds(&self, reads: &mut ReadsBetween) {
        let (may_walk, seen) = (self.clone(), Arc::clone(&reads.seen));
        reads.lists = Box::new(move |_| {
            let deadline = Instant::now() + Duration::from_secs(60);
            while may_walk.0.load(Ordering::SeqCst) < sweeps(&seen) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(1));
            }
            true
        });
    }
}

/// More comes than is kept one by one while the first sweep walks, and again while the second does. What was dropped
/// then is made good by the sweep after it, and not by the one that walked.
#[tokio::test(flavor = "multi_thread")]
async fn words_are_behind_from_when_changes_are_dropped_until_a_sweep_that_began_after_it_has_ended() -> Result<()> {
    const BEHIND: (WordsLevel, Option<WhyNotLevel>) = (WordsLevel::Behind, None);
    let harbour = Harbour::new().await?;
    harbour.task("Count the lanterns").await?;
    let (search, mut reads, may_walk) = (harbour.search(), harbour.reads_as_the_daemon(), MayWalk::default());
    search.heard.forget_what_waits();
    may_walk.holds(&mut reads);
    let seen = Arc::clone(&reads.seen);
    harbour.keeps(&search, reads);
    for nth in 1..=2 {
        until("a sweep begins", || sweeps(&seen) == nth).await;
        search.heard.hears(Tasks, (0..=LONGEST_SET).map(|_| EntityId::random()), false, 1);
        assert_eq!(words(&search), BEHIND, "as the sweep {nth} walks");
        may_walk.one_more();
    }
    until("the last sweep begins", || sweeps(&seen) == 3).await;
    assert_eq!(words(&search), BEHIND, "no sweep that began after the last was dropped has ended");
    may_walk.one_more();
    stand(&search, CURRENT).await;
    assert_eq!(sweeps(&seen), 3);
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_query_that_loses_rows_while_a_sweep_walks_puts_the_words_in_doubt_at_once() -> Result<()> {
    let harbour = Harbour::new().await?;
    harbour.task("Count the lanterns").await?;
    let (search, mut reads, may_walk) = (harbour.search(), harbour.reads_as_the_daemon(), MayWalk::default());
    may_walk.holds(&mut reads);
    let seen = Arc::clone(&reads.seen);
    harbour.keeps(&search, reads);
    until("a sweep begins", || sweeps(&seen) == 1).await;
    assert_eq!(words(&search), (WordsLevel::CatchingUp, None));
    search.heard.loses_rows(Tasks);
    assert_eq!(words(&search), (WordsLevel::Behind, Some(WhyNotLevel::ViewInDoubt)));
    may_walk.one_more();
    Ok(())
}
