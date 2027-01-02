//! What stops the worker in the midst of its work: a reading that panics or never ends, and a query whose ids cannot be
//! had.

use super::*;

/// So short that a reading which never ends is soon given up. One that is made in memory ends as it is first asked.
fn soon_given_up() -> Bounds {
    Bounds { longest_read: Duration::from_millis(20), ..bounds() }
}

/// The reading of one record stops the worker once, in the first round or in the first sweep. The sweep after that is
/// kept waiting, so that what is told and what is held meanwhile can be looked at.
#[tokio::test(flavor = "multi_thread")]
async fn a_reading_that_stops_the_worker_once_puts_the_words_behind_until_a_sweep_has_ended() -> Result<()> {
    for (fails, in_a_sweep) in
        [(Fails::NeverEnds, false), (Fails::NeverEnds, true), (Fails::Panics, false), (Fails::Panics, true)]
    {
        let harbour = Harbour::new().await?;
        harbour.holds(&lacking("gone"))?;
        let search = harbour.search();
        let lanterns = harbour.task("Count the lanterns").await?;
        until("it is heard", || search.heard.len() > 0).await;

        let (sweeps, has_stopped, goes_on) = (Gate::default(), Gate::default(), Gate::default());
        let (is_swept, is_stopped) = (sweeps.clone(), has_stopped.clone());
        let mut reads = harbour.reads_or(fails, move |_| {
            let stops_now = is_swept.is_open() == in_a_sweep && !is_stopped.is_open();
            if stops_now {
                is_stopped.open();
            }
            !stops_now
        });
        let waits = goes_on.clone();
        reads.lists = Box::new(move |_| {
            if has_stopped.is_open() {
                waits.holds_the_thread();
            }
            sweeps.open();
            true
        });
        harbour.keeps_within(soon_given_up(), &search, reads);
        stand(&search, (WordsLevel::Behind, Some(WhyNotLevel::Failed))).await;
        assert_eq!(search.stands().words.unreadable, 1, "{fails:?}, in a sweep: {in_a_sweep}");
        assert!(harbour.holding("lanterns")?.contains(&"gone".to_owned()), "nothing was taken out");

        goes_on.open();
        stand(&search, CURRENT).await;
        assert_eq!((harbour.holding("lanterns")?, search.stands().words.unreadable), (in_order([lanterns]), 0));
        let nets = harbour.task("Mend the nets").await?;
        found(&harbour, "nets", [nets]).await;
    }
    Ok(())
}

/// The first sweep stops at it, and so does the second. The third goes past it, and has all others.
#[tokio::test(flavor = "multi_thread")]
async fn a_record_that_stops_the_worker_twice_is_read_no_more_until_it_changes() -> Result<()> {
    for fails in [Fails::NeverEnds, Fails::Panics] {
        let harbour = Harbour::new().await?;
        let lanterns = harbour.task("Count the lanterns").await?;
        let mut nets = Vec::new();
        for _ in 0..5 {
            nets.push(harbour.task("Mend the nets").await?);
        }
        let search = harbour.search();
        let is_mended = Gate::default();
        let mended = is_mended.clone();
        let reads = harbour.reads_or(fails, move |read| read.id != lanterns || mended.is_open());
        let seen = Arc::clone(&reads.seen);
        let read = Seen::Read(SearchedId { of: Tasks, id: lanterns });
        harbour.keeps_within(soon_given_up(), &search, reads);
        stand(&search, CURRENT).await;
        assert_eq!((search.stands().words.unreadable, how_often(&seen, read)), (1, 2), "{fails:?}");
        found(&harbour, "nets", nets.iter().copied()).await;

        nets.push(harbour.task("Dry the nets").await?);
        found(&harbour, "nets", nets).await;
        assert_eq!(how_often(&seen, read), 2, "nobody reads it meanwhile");
        is_mended.open();
        retitle(&harbour.alpha, lanterns, "Count the lamps").await?;
        found(&harbour, "lamps", [lanterns]).await;
        unreadable(&search, 0).await;
    }
    Ok(())
}

/// The change that mends the record is among more than are kept one by one, so nobody hears which records changed.
#[tokio::test(flavor = "multi_thread")]
async fn a_record_that_was_given_up_is_read_again_by_the_sweep_for_changes_that_were_dropped() -> Result<()> {
    let harbour = Harbour::new().await?;
    let lanterns = harbour.task("Count the lanterns").await?;
    let (search, is_mended) = (harbour.search(), Gate::default());
    let mended = is_mended.clone();
    let reads = harbour.reads_or(Fails::Panics, move |read| read.id != lanterns || mended.is_open());
    let seen = Arc::clone(&reads.seen);
    let read = Seen::Read(SearchedId { of: Tasks, id: lanterns });
    harbour.keeps(&search, reads);
    stand(&search, CURRENT).await;
    assert_eq!((search.stands().words.unreadable, how_often(&seen, read)), (1, 2), "it was given up");

    is_mended.open();
    search.heard.hears(Tasks, (0..=LONGEST_SET).map(|_| EntityId::random()), false, 1);
    unreadable(&search, 0).await;
    stand(&search, CURRENT).await;
    assert_eq!(harbour.holding("lanterns")?, in_order([lanterns]));
    Ok(())
}

/// The list of the relations, for which a sweep asks once it has read the tasks, is refused, or the asking for it
/// panics, until the test has looked.
#[tokio::test(flavor = "multi_thread")]
async fn a_sweep_without_the_ids_of_a_query_takes_nothing_out_and_blames_no_record() -> Result<()> {
    for panics in [false, true] {
        let harbour = Harbour::new().await?;
        harbour.holds(&lacking("gone"))?;
        let lanterns = harbour.task("Count the lanterns").await?;
        let (search, mut reads, is_mended) = (harbour.search(), harbour.reads_as_the_daemon(), Gate::default());
        let mended = is_mended.clone();
        reads.lists = Box::new(move |of| {
            let is_given = of != SearchedQuery::Relations || mended.is_open();
            assert!(is_given || !panics, "a test has the list panic");
            is_given
        });
        harbour.keeps(&search, reads);
        stand(&search, (WordsLevel::Behind, Some(WhyNotLevel::Failed))).await;
        assert_eq!(search.stands().words.unreadable, 0, "it panics: {panics}");
        assert!(harbour.holding("lanterns")?.contains(&"gone".to_owned()));
        is_mended.open();
        stand(&search, CURRENT).await;
        assert_eq!(harbour.holding("lanterns")?, in_order([lanterns]));
    }
    Ok(())
}

/// The reading that panics takes both files away first, with the two that stand beside each.
#[tokio::test(flavor = "multi_thread")]
async fn after_a_panic_both_files_are_opened_anew_and_filled_again() -> Result<()> {
    let harbour = Harbour::new().await?;
    let (lanterns, nets) = (harbour.task("Count the lanterns").await?, harbour.task("Mend the nets").await?);
    let search = harbour.search();
    let (paths, has_panicked) = (harbour.paths(), Gate::default());
    let reads = harbour.reads_or(Fails::Panics, move |_| {
        if has_panicked.is_open() {
            return true;
        }
        has_panicked.open();
        for file in [paths.search_words_path(), paths.search_vectors_path()] {
            std::fs::remove_file(&file).expect("both files are there");
            for beside in ["-wal", "-shm"] {
                // SQLite need not have made them yet.
                let _ = std::fs::remove_file(format!("{}{beside}", file.display()));
            }
        }
        false
    });
    harbour.keeps(&search, reads);
    stand(&search, CURRENT).await;
    assert_eq!(harbour.holding("lanterns")?, in_order([lanterns]));
    assert_eq!(harbour.holding("nets")?, in_order([nets]));
    let file = Connection::open(harbour.paths().search_words_path())?;
    let keeps: String = file.query_row("SELECT instance_id FROM keeper", [], |row| row.get(0))?;
    assert_eq!((keeps.as_str(), harbour.vectors()?.len()), ("daemon-a", 0));
    Ok(())
}
