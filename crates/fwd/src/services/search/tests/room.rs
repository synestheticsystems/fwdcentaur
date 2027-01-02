//! The floor of free space: what is written below it, and what becomes of the words until there is room again.

use super::*;
use fwd_core::search_contract::health::search_health::{TableState, WhyTableClosed};
use fwd_core::search_contract::likeness::LikenessOff;
use fwd_search::search::searcher::Searcher;
use fwd_search::search::{KeptWords, SearchOptions};
use fwd_search::SearchIndex;
use std::time::Instant;

const NO_ROOM: (WordsLevel, Option<WhyNotLevel>) = (WordsLevel::Behind, Some(WhyNotLevel::NoRoom));

/// The records that a search of alpha for `word` finds by words, with the daemon's own word on how they stand.
fn searched(harbour: &Harbour, search: &SearchKeeping, word: &str) -> Result<Vec<String>> {
    let index = SearchIndex::open_read_only(&harbour.paths().search_words_path(), Duration::from_secs(1))?;
    let (keeper, project) = (keeper("daemon-a"), harbour.alpha.record().to_base64());
    let kept = KeptWords { keeper: &keeper, state: &search.stands().words };
    let searcher = Searcher { project: &project, scopes: &[], session: None };
    let likeness = |_: &_| Err(LikenessOff::NoEmbedder);
    let answer = index.search(word, &[], &kept, &searcher, &SearchOptions::default(), likeness)?;
    Ok(answer.lines.into_iter().map(|line| line.record).collect())
}

#[tokio::test(flavor = "multi_thread")]
async fn on_a_full_disk_a_new_folder_gets_an_empty_file_of_words_and_no_table() -> Result<()> {
    let (harbour, disk) = (Harbour::new().await?, Disk::default());
    let lanterns = harbour.task("Count the lanterns").await?;
    disk.is_full(true);
    let search = harbour.search();
    harbour.keeps_on(disk.free(), bounds(), &search, harbour.reads_as_the_daemon());
    stand(&search, NO_ROOM).await;
    let nets = harbour.task("Mend the nets").await?;
    assert_eq!(searched(&harbour, &search, "lanterns")?, [] as [String; 0], "a search answers, and finds nothing");
    assert_eq!(search.stands().vectors, TableState { level: TableLevel::NotOpenYet, reason: None });
    assert!(!harbour.paths().search_vectors_path().exists());

    disk.is_full(false);
    stand(&search, CURRENT).await;
    assert_eq!((harbour.holding("lanterns")?, harbour.holding("nets")?), (in_order([lanterns]), in_order([nets])));
    assert_eq!(search.stands().vectors.level, TableLevel::Open);
    Ok(())
}

/// A title has changed since a daemon before this one filled the folder, and the vector of another task stands under a
/// project that the task has left.
#[tokio::test(flavor = "multi_thread")]
async fn on_a_full_disk_nothing_of_a_filled_folder_changes_but_who_keeps_it() -> Result<()> {
    let (harbour, disk) = (Harbour::new().await?, Disk::default());
    let lanterns = harbour.task("Count the lanterns").await?;
    let nets = harbour.task("Mend the nets").await?;
    harbour.holds_vectors(&model("counts", 1), &[(nets, "Mend the nets")])?;
    let before = harbour.search();
    let reads = harbour.reads_as_the_daemon();
    before.keep_within(bounds(), reads, disk.free(), &harbour.paths(), keeper("daemon-before"));
    stand(&before, CURRENT).await;
    drop(before);
    harbour.is_let_go().await;
    Connection::open(harbour.paths().search_vectors_path())?.execute("UPDATE vector SET project = 'elsewhere'", [])?;
    let vectors = harbour.vectors()?;
    retitle(&harbour.alpha, lanterns, "Count the lamps").await?;

    disk.is_full(true);
    let search = harbour.search();
    harbour.keeps_on(disk.free(), bounds(), &search, harbour.reads_as_the_daemon());
    stand(&search, NO_ROOM).await;
    assert_eq!(searched(&harbour, &search, "lanterns")?, in_order([lanterns]), "by the daemon that keeps it now");
    assert_eq!((harbour.holding("lamps")?, harbour.vectors()?), (vec![], vectors.clone()));

    disk.is_full(false);
    stand(&search, CURRENT).await;
    assert_eq!(harbour.holding("lamps")?, in_order([lanterns]));
    assert_ne!(harbour.vectors()?, vectors, "the vector is under the project of its task");
    Ok(())
}

/// The disk fills up as the walk is in its first part of three. A title changes before there is room again.
#[tokio::test(flavor = "multi_thread")]
async fn a_disk_that_fills_up_while_a_sweep_walks_has_it_dropped_and_what_changed_found_later() -> Result<()> {
    let (harbour, disk) = (Harbour::new().await?, Disk::default());
    harbour.holds(&lacking("gone"))?;
    let mut tasks = Vec::new();
    for _ in 0..3 * IDS_IN_A_ROUND {
        tasks.push(harbour.task("Count the nets").await?);
    }
    let search = harbour.search();
    search.heard.forget_what_waits();
    let (fills, has_filled) = (disk.clone(), Gate::default());
    let reads = harbour.reads_or(Fails::ForItself, move |_| {
        if !has_filled.is_open() {
            has_filled.open();
            fills.is_full(true);
        }
        true
    });
    let seen = Arc::clone(&reads.seen);
    harbour.keeps_on(disk.free(), bounds(), &search, reads);
    stand(&search, NO_ROOM).await;
    let reads_made = || {
        let seen = seen.lock().expect("nothing panics with it");
        seen.iter().filter(|seen| matches!(seen, Seen::Read(_))).count()
    };
    assert!(reads_made() < 2 * IDS_IN_A_ROUND, "{} were read", reads_made());
    assert_eq!(harbour.holding("lanterns")?, ["gone"], "nothing is taken out");

    retitle(&harbour.alpha, tasks[0], "Count the lamps").await?;
    disk.is_full(false);
    stand(&search, CURRENT).await;
    found(&harbour, "lamps", [tasks[0]]).await;
    assert_eq!(harbour.holding("nets")?.len(), tasks.len() - 1);
    assert_eq!(harbour.holding("lanterns")?, [] as [String; 0]);
    Ok(())
}

/// A service whose words are level, on a disk that has filled up since. Only the table, which is damaged, is to be
/// tried again, and was looked for room for `looks` times.
async fn level_on_a_full_disk(room: (Duration, Duration), looks: usize) -> Result<(Harbour, Disk, SearchKeeping)> {
    let (harbour, disk) = (Harbour::new().await?, Disk::default());
    std::fs::create_dir_all(harbour.paths().search_dir())?;
    std::fs::write(harbour.paths().search_vectors_path(), "no database at all, ".repeat(100))?;
    let search = harbour.search();
    harbour.keeps_on(disk.free(), Bounds { room, ..bounds() }, &search, harbour.reads_as_the_daemon());
    stand(&search, CURRENT).await;
    disk.is_full(true);
    until("it is looked for room", || disk.found_full() >= looks).await;
    Ok((harbour, disk, search))
}

/// The next look at the disk never comes, so what puts the words behind is the change.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_that_comes_while_there_is_no_room_puts_the_words_behind_at_once() -> Result<()> {
    let (harbour, disk, search) = level_on_a_full_disk((HOUR, HOUR), 1).await?;
    assert_eq!(words(&search), CURRENT);
    let before = fwd_core::now_ms();
    harbour.task("Mend the nets").await?;
    stand(&search, NO_ROOM).await;
    assert_eq!(disk.found_full(), 1);
    let last_level_ms = search.stands().words.last_level_ms;
    assert!(last_level_ms >= Some(before), "they were level until it came: {last_level_ms:?}, and not {before}");
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn words_that_are_level_stay_current_on_a_full_disk_until_something_of_theirs_waits() -> Result<()> {
    let (harbour, disk, search) = level_on_a_full_disk(bounds().room, 4).await?;
    let damaged = TableState { level: TableLevel::Closed, reason: Some(WhyTableClosed::Damaged) };
    assert_eq!((words(&search), search.stands().vectors), (CURRENT, damaged));

    let nets = harbour.task("Mend the nets").await?;
    stand(&search, NO_ROOM).await;
    disk.is_full(false);
    stand(&search, CURRENT).await;
    assert_eq!(harbour.holding("nets")?, in_order([nets]));
    Ok(())
}

/// What tells the free space panics, each time until the test has looked.
#[tokio::test(flavor = "multi_thread")]
async fn a_look_at_the_disk_that_panics_is_made_again_only_after_its_pause() -> Result<()> {
    const PAUSE: Duration = Duration::from_millis(100);
    let (harbour, is_mended) = (Harbour::new().await?, Gate::default());
    let lanterns = harbour.task("Count the lanterns").await?;
    let looks: Arc<Mutex<Vec<Instant>>> = Arc::default();
    let (looked, mended) = (Arc::clone(&looks), is_mended.clone());
    let free: FreeSpace = Box::new(move |_| {
        looked.lock().expect("nothing panics with it").push(Instant::now());
        assert!(mended.is_open(), "a test has the look at the disk panic");
        Ok(u64::MAX)
    });
    let search = harbour.search();
    harbour.keeps_on(free, Bounds { room: (PAUSE, PAUSE), ..bounds() }, &search, harbour.reads_as_the_daemon());
    until("it is looked three times", || looks.lock().expect("nothing panics with it").len() >= 3).await;
    assert_eq!(words(&search), (WordsLevel::Behind, Some(WhyNotLevel::Failed)));
    let looks = looks.lock().expect("nothing panics with it")[..3].to_vec();
    assert!(looks.windows(2).all(|two| two[1] - two[0] >= PAUSE), "{looks:?}");
    is_mended.open();
    stand(&search, CURRENT).await;
    assert_eq!((harbour.holding("lanterns")?, search.stands().words.unreadable), (in_order([lanterns]), 0));
    Ok(())
}
