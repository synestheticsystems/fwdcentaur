//! The service as the daemon runs it, over a store in memory, with short pauses and a test between the steps of a
//! reading.

use super::heard::searched::{SearchedId, SearchedQuery};
use super::made_up::{
    how_often, in_order, lacking, model, sweeps, until, Disk, Fails, Gate, Harbour, MomentOfATry, ReadsBetween, Seen,
    Then,
};
use super::*;
use crate::search_records::made_up::retitle;
use crate::search_records::made_up::two::{two, Two};
use crate::services::standing_queries::{rows_of, Asked};
use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::EntityId;
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::{ensure, Result};
use fwd_core::daemon::try_lock;
use fwd_core::durable;
use fwd_core::model::PrincipalKind;
use fwd_core::ops::{self, CreateScope};
use fwd_core::project_graph::ProjectGraph;
use fwd_core::search_contract::health::search_health::TableLevel;
use fwd_core::search_contract::health::words_state::{WhyNotLevel, WordsLevel};
use rusqlite::Connection;
use std::collections::HashSet;
use std::time::Duration;
use SearchedQuery::{Scopes, Tasks};

mod another_daemon;
mod asked;
mod drift;
mod one_record;
mod queries;
mod room;
mod stopped;
mod table;
mod told;

/// How long is never waited for.
const HOUR: Duration = Duration::from_secs(60 * 60);

/// Pauses that a test does not wait for, and a share of drift that is never passed, so that no sweep finds what a
/// listener missed.
fn bounds() -> Bounds {
    let short = (Duration::from_millis(1), Duration::from_millis(20));
    Bounds {
        opening: short,
        words: short,
        failed_ids: short,
        table: short,
        room: short,
        queries: short,
        longest_try: HOUR,
        floor: 1,
        longest_read: HOUR,
        drift_allowed: 1e9,
    }
}

fn keeper(instance_id: &str) -> Keeper {
    Keeper { instance_id: instance_id.into() }
}

impl Harbour {
    /// The service over this store's queries, which hears and keeps nothing yet.
    fn search(&self) -> SearchKeeping {
        SearchKeeping::listening(self.node.clone(), &self.queries, EarlyLock::tried(&self.paths()))
    }

    /// Has `search` keep the files, reading through `reads`.
    fn keeps(&self, search: &SearchKeeping, reads: ReadsBetween) {
        self.keeps_within(bounds(), search, reads);
    }

    fn keeps_within(&self, bounds: Bounds, search: &SearchKeeping, reads: ReadsBetween) {
        self.keeps_on(Disk::default().free(), bounds, search, reads);
    }

    fn keeps_on(&self, free: FreeSpace, bounds: Bounds, search: &SearchKeeping, reads: ReadsBetween) {
        search.keep_within(bounds, reads, free, &self.paths(), keeper("daemon-a"));
    }

    fn reads_as_the_daemon(&self) -> ReadsBetween {
        self.reads(|_, _| async { Then::GoesOn })
    }

    /// Has `search` keep the files as the daemon has it, by its own numbers and on the disk as it is.
    fn keeps_as_the_daemon(&self, search: &SearchKeeping) -> Result<()> {
        let (folder, floor) = (self.folder.path(), Bounds::OF_THE_DAEMON.floor);
        let free = fs4::available_space(folder)?;
        ensure!(free >= floor, "this test needs {floor} bytes free on the disk of {}: {free} are", folder.display());
        search.keep(&self.paths(), keeper("daemon-a"));
        Ok(())
    }

    /// Waits until no worker holds the folder, as one that is told to stop does until it has ended.
    async fn is_let_go(&self) {
        let lock = self.paths().search_lock();
        until("the folder is let go", || try_lock(&lock).is_ok_and(|lock| lock.is_some())).await;
    }
}

fn words(search: &SearchKeeping) -> (WordsLevel, Option<WhyNotLevel>) {
    let words = search.stands().words;
    (words.level, words.reason)
}

const CURRENT: (WordsLevel, Option<WhyNotLevel>) = (WordsLevel::Current, None);

/// Waits until `word` is among the words of `tasks` and of no other record.
async fn found(harbour: &Harbour, word: &str, tasks: impl IntoIterator<Item = EntityId>) {
    let mut tasks: Vec<String> = tasks.into_iter().map(|id| id.to_base64()).collect();
    tasks.sort();
    until(&format!("{word} is found"), || harbour.holding(word).is_ok_and(|found| found == tasks)).await;
}

async fn unreadable(search: &SearchKeeping, wanted: usize) {
    until(&format!("{wanted} are not taken in"), || search.stands().words.unreadable == wanted).await;
}

async fn stand(search: &SearchKeeping, wanted: (WordsLevel, Option<WhyNotLevel>)) {
    until(&format!("the words are {wanted:?}"), || words(search) == wanted).await;
}

/// A task is made and another gets a new title after the service listens and before it is told to keep the files.
/// Both wait by then, and are found.
#[tokio::test(flavor = "multi_thread")]
async fn what_changes_before_the_files_are_kept_is_heard_and_found() -> Result<()> {
    let harbour = Harbour::new().await?;
    let edited = harbour.task("Count the lanterns").await?;
    let search = harbour.search();
    retitle(&harbour.alpha, edited, "Count the lamps").await?;
    let made = harbour.task("Trim the lamps").await?;
    until("both are heard", || search.heard.len() >= 2).await;
    assert_eq!(words(&search), (WordsLevel::NotOpenYet, None));

    harbour.keeps_as_the_daemon(&search)?;
    stand(&search, CURRENT).await;
    assert_eq!(harbour.holding("lamps")?, in_order([edited, made]));
    let stands = search.stands();
    assert_eq!((stands.vectors.level, stands.words.unreadable), (TableLevel::Open, 0));
    assert!(stands.words.last_level_ms.is_some());
    let later = harbour.task("Light the lamps").await?;
    until("a later one is found by its listener", || {
        harbour.holding("lamps").is_ok_and(|found| found == in_order([edited, made, later]))
    })
    .await;
    Ok(())
}

/// Routing's queries hold their rows, and the wait for the scopes goes on as the task is made. No listener stands
/// yet, so the first sweep alone can find it.
#[tokio::test(flavor = "multi_thread")]
async fn what_is_made_while_the_start_still_waits_for_a_query_is_found_after_it() -> Result<()> {
    let two = two().await?;
    let asked = Asked::of(&NodeGraph::new(two.node.clone()))?;
    let (scopes, intentions) = (rows_of(&asked.scopes), rows_of(&asked.intentions));
    let (alpha, ines) = (two.alpha.clone(), two.ines);
    let made = Arc::new(Mutex::new(None));
    let makes = Arc::clone(&made);
    let scopes = async move {
        let task = made_up::task(&alpha, ines, "Count the lanterns").await.expect("a task is made");
        *makes.lock().expect("nothing panics with it") = Some(task);
        scopes.await
    };
    let queries = asked.settled(scopes, intentions, Duration::from_secs(60)).await?;
    let harbour = Harbour::with(two, queries)?;
    let search = harbour.search();
    harbour.keeps_as_the_daemon(&search)?;
    stand(&search, CURRENT).await;
    let made = made.lock().expect("nothing panics with it").expect("the wait has ended");
    assert_eq!(harbour.holding("lanterns")?, in_order([made]));
    Ok(())
}

/// More is heard at each reading than a round takes, and it never ends. The scope cannot be read, and is not heard
/// of again.
#[tokio::test(flavor = "multi_thread")]
async fn a_steady_run_of_changes_keeps_neither_a_sweep_nor_what_failed_from_its_turn() -> Result<()> {
    let harbour = Harbour::new().await?;
    let quay = CreateScope { title: "The quay".into(), intention: "No boat waits".into(), ..Default::default() };
    let quay = SearchedId { of: Scopes, id: ops::create_scope(&harbour.alpha, harbour.ines, quay).await? };
    let mut tasks = Vec::new();
    for _ in 0..3 * IDS_IN_A_ROUND {
        tasks.push(harbour.task("Count the lanterns").await?);
    }
    let search = harbour.search();
    search.heard.forget_what_waits();
    search.heard.hears(Tasks, tasks.iter().copied(), false, 1);
    let (heard, all) = (Arc::clone(&search.heard), tasks.clone());
    let reads = harbour.reads(move |_, id| {
        heard.hears(Tasks, all.iter().copied(), false, 1);
        async move {
            match id == quay {
                true => Then::IsNotRead,
                false => Then::GoesOn,
            }
        }
    });
    let seen = Arc::clone(&reads.seen);
    harbour.keeps(&search, reads);

    let seen = || seen.lock().expect("nothing panics with it").clone();
    until("the scope is tried again and again", || {
        seen().iter().filter(|seen| **seen == Seen::Read(quay)).count() >= 4
    })
    .await;
    assert_eq!((words(&search), search.stands().words.unreadable), (CURRENT, 1), "the sweep came to its end");
    let before_the_sweep = seen().iter().take_while(|seen| matches!(seen, Seen::Read(_))).count();
    assert_eq!(before_the_sweep, IDS_IN_A_ROUND, "one round came first");
    Ok(())
}

/// The files are level, since a daemon before this one left them so. That says nothing until this one's own sweep has
/// ended. A write that fails meanwhile puts the words behind, and the next sweep makes that good.
#[tokio::test(flavor = "multi_thread")]
async fn the_words_are_catching_up_until_this_daemons_own_sweep_has_ended() -> Result<()> {
    let harbour = Harbour::new().await?;
    let lanterns = harbour.task("Count the lanterns").await?;
    let before = harbour.search();
    harbour.keeps(&before, harbour.reads_as_the_daemon());
    stand(&before, CURRENT).await;
    drop(before);
    harbour.is_let_go().await;

    let goes_on = Arc::new(tokio::sync::Semaphore::new(0));
    let waits = Arc::clone(&goes_on);
    let search = harbour.search();
    let reads = harbour.reads(move |_, _| {
        let waits = Arc::clone(&waits);
        async move {
            drop(waits.acquire().await);
            Then::GoesOn
        }
    });
    let seen = Arc::clone(&reads.seen);
    harbour.keeps(&search, reads);
    until("the sweep reads", || !seen.lock().expect("nothing panics with it").is_empty()).await;
    assert_eq!((words(&search), search.stands().words.last_level_ms), ((WordsLevel::CatchingUp, None), None));

    let another = Connection::open(harbour.paths().search_words_path())?;
    another.execute_batch("BEGIN IMMEDIATE")?;
    let nets = harbour.task("Mend the lanterns").await?;
    goes_on.add_permits(1);
    stand(&search, (WordsLevel::Behind, Some(WhyNotLevel::Failed))).await;
    another.execute_batch("ROLLBACK")?;
    stand(&search, CURRENT).await;
    assert_eq!(harbour.holding("lanterns")?, in_order([lanterns, nets]));
    assert_eq!(search.stands().words.unreadable, 0, "it was the file's fault, and no record's");
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reading_that_never_returns_is_ended_by_the_stop_and_nothing_follows_it() -> Result<()> {
    let harbour = Harbour::new().await?;
    harbour.task("Count the lanterns").await?;
    harbour.task("Mend the nets").await?;
    let search = harbour.search();
    let reads = harbour.reads_or(Fails::NeverEnds, |_| false);
    let seen = Arc::clone(&reads.seen);
    harbour.keeps(&search, reads);
    let reads_begun = || {
        let seen = seen.lock().expect("nothing panics with it");
        seen.iter().filter(|seen| matches!(seen, Seen::Read(_))).count()
    };
    until("a reading has begun", || reads_begun() == 1).await;
    search.stop();
    harbour.is_let_go().await;
    assert_eq!(reads_begun(), 1, "no other record is read");
    assert_eq!(words(&search), (WordsLevel::CatchingUp, None), "and no failure is told");
    assert!(harbour.holding("lanterns")?.is_empty() && harbour.holding("nets")?.is_empty());
    Ok(())
}

/// The look at the disk returns only once the test has looked, so the worker cannot let go of anything by itself.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_that_reads_the_store_is_held_once_the_stop_has_returned_whatever_the_worker_is_at() -> Result<()> {
    let harbour = Harbour::new().await?;
    let (looks, goes_on, held) = (Gate::default(), Gate::default(), Arc::new(()));
    let (is_looking, waits, is_held) = (looks.clone(), goes_on.clone(), Arc::downgrade(&held));
    let free: FreeSpace = Box::new(move |_| {
        looks.open();
        waits.holds_the_thread();
        Ok(u64::MAX)
    });
    let mut reads = harbour.reads_as_the_daemon();
    reads.lists = Box::new(move |_| Arc::strong_count(&held) > 0);
    let search = harbour.search();
    harbour.keeps_on(free, bounds(), &search, reads);
    is_looking.opens().await;
    assert!(is_held.upgrade().is_some(), "the worker has it until then");

    search.stop();
    assert!(is_held.upgrade().is_none());
    harbour.task("Count the lanterns").await?;
    assert_eq!(search.heard.len(), 0, "no listener stands");
    assert!(try_lock(&harbour.paths().search_lock())?.is_none(), "the worker is still at it");
    goes_on.open();
    harbour.is_let_go().await;
    Ok(())
}

/// The node is reset, by which every query gives its records as removed and holds none any more.
#[tokio::test(flavor = "multi_thread")]
async fn what_the_files_hold_stands_when_the_queries_lose_their_rows() -> Result<()> {
    let store = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
    let node = store.context_async(DEFAULT_CONTEXT).await?;
    let alpha = ProjectGraph::ensure(node.clone(), uuid::Uuid::new_v4(), "harbour").await?;
    let ines = ops::ensure_principal(&alpha, "ines", "Ines", PrincipalKind::Human, None).await?;
    let queries = StandingQueries::open(&NodeGraph::new(node.clone())).await?;
    let harbour = Harbour::with(Two { node, beta: alpha.clone(), alpha, ines, omar: ines }, queries)?;
    let lanterns = harbour.task("Count the lanterns").await?;
    let before = harbour.search();
    harbour.keeps(&before, harbour.reads_as_the_daemon());
    stand(&before, CURRENT).await;
    drop(before);
    harbour.is_let_go().await;

    let search = harbour.search();
    search.heard.forget_what_waits();
    store.reset().await?;
    until("the tasks are marked", || search.heard.lost_rows().contains(&Tasks)).await;
    assert_eq!(search.heard.len(), 0, "what was removed is not put down");
    let reads = harbour.reads_as_the_daemon();
    let seen = Arc::clone(&reads.seen);
    harbour.keeps(&search, reads);
    let every_query: HashSet<SearchedQuery> = SearchedQuery::ALL.into();
    until("a sweep goes over every query", || {
        let seen = seen.lock().expect("nothing panics with it");
        let listed = seen.iter().filter_map(|seen| match seen {
            Seen::Listed(of) => Some(*of),
            Seen::Read(_) => None,
        });
        listed.collect::<HashSet<_>>() == every_query
    })
    .await;
    stand(&search, (WordsLevel::Behind, Some(WhyNotLevel::ViewInDoubt))).await;
    search.stop();
    harbour.is_let_go().await;
    assert_eq!(harbour.holding("lanterns")?, in_order([lanterns]));
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_damaged_file_of_words_ends_the_worker_and_nothing_is_put_down_for_it_any_more() -> Result<()> {
    let harbour = Harbour::new().await?;
    let file = harbour.paths().search_words_path();
    std::fs::create_dir_all(harbour.paths().search_dir())?;
    std::fs::write(&file, "no database at all, ".repeat(100))?;
    let search = harbour.search();
    harbour.task("Count the lanterns").await?;
    harbour.keeps(&search, harbour.reads_as_the_daemon());
    stand(&search, (WordsLevel::Failed, Some(WhyNotLevel::Failed))).await;
    harbour.is_let_go().await;
    harbour.task("Mend the nets").await?;
    assert_eq!(search.heard.len(), 0, "neither what waited nor what is made now");
    assert!(std::fs::read(&file)?.starts_with(b"no database at all"), "the file is left as it is");
    Ok(())
}

/// The page where the rows of records begin is damaged, which shows only as the first of two is handed in.
#[tokio::test(flavor = "multi_thread")]
async fn damage_that_shows_in_a_round_ends_the_worker_and_what_it_had_taken_waits_for_nobody() -> Result<()> {
    let harbour = Harbour::new().await?;
    let before = harbour.search();
    harbour.keeps(&before, harbour.reads_as_the_daemon());
    stand(&before, CURRENT).await;
    drop(before);
    harbour.is_let_go().await;
    let file = harbour.paths().search_words_path();
    let (page, size): (usize, usize) = Connection::open(&file)?.query_row(
        "SELECT rootpage, page_size FROM sqlite_master, pragma_page_size WHERE name = 'record'",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let mut bytes = std::fs::read(&file)?;
    bytes[(page - 1) * size..page * size].fill(0xff);
    std::fs::write(&file, bytes)?;

    let search = harbour.search();
    harbour.task("Count the lanterns").await?;
    harbour.task("Mend the nets").await?;
    until("both are heard", || search.heard.len() >= 2).await;
    harbour.keeps(&search, harbour.reads_as_the_daemon());
    stand(&search, (WordsLevel::Failed, Some(WhyNotLevel::Failed))).await;
    harbour.is_let_go().await;
    assert_eq!(search.heard.len(), 0);
    assert_eq!(search.stands().vectors.level, TableLevel::NotOpenYet, "the table is let go too");
    Ok(())
}
