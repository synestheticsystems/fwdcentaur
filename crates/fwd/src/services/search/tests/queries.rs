//! A standing query of search's own that was not ready as the services started, and is read again while the daemon runs.

use super::*;
use crate::search_records::made_up::two::two_over;
use ankurah::error::RetrievalError;
use fwd_core::model::MessagePriority;
use fwd_core::ops::MessageContext;
use std::future::{pending, ready};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Weak;

const NOT_OPEN: (WordsLevel, Option<WhyNotLevel>) = (WordsLevel::Behind, Some(WhyNotLevel::LiveQueryNotOpen));

/// What the start made of the query of scopes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Was {
    Late,
    Failed,
    Refused,
}

async fn scope(graph: &ProjectGraph, by: EntityId, title: &str) -> Result<EntityId> {
    let scope = CreateScope { title: title.into(), intention: "No boat waits".into(), ..Default::default() };
    ops::create_scope(graph, by, scope).await
}

/// A project that has the scope "The mole", whose query of scopes was not ready, and the same project through another
/// node over its store. Of what is written through that one, no query of the first hears, as of what is written while it
/// opens.
async fn not_ready(was: Was) -> Result<(Harbour, ProjectGraph, EntityId)> {
    let store = SqliteStorageEngine::open_in_memory().await?;
    let beside = SqliteStorageEngine::new(store.pool().clone()).await?;
    let two = two_over(store).await?;
    let mole = scope(&two.alpha, two.ines, "The mole").await?;
    let beside = durable::open(beside).await?.context_async(DEFAULT_CONTEXT).await?;
    let projects = NodeGraph::new(beside).projects().await?;
    let alpha = projects.into_iter().find(|project| project.record() == two.alpha.record());

    let mut asked = Asked::of(&NodeGraph::new(two.node.clone()))?;
    // Both hold their rows by now, whatever the start is told of them.
    rows_of(&asked.scopes).await?;
    rows_of(&asked.intentions).await?;
    let refused = || RetrievalError::Other("a test says so".into());
    if was == Was::Refused {
        asked.scopes = Err(refused());
    }
    let (scopes, intentions) = (rows_of(&asked.scopes), rows_of(&asked.intentions));
    let queries = match was {
        Was::Late => asked.settled(pending(), intentions, Duration::from_millis(50)).await?,
        Was::Failed => asked.settled(ready(Err(refused())), intentions, HOUR).await?,
        Was::Refused => asked.settled(scopes, intentions, HOUR).await?,
    };
    let unready: Vec<&str> = queries.unready().iter().map(|(records, _)| *records).collect();
    assert_eq!(unready, ["scopes"]);
    Ok((Harbour::with(two, queries)?, alpha.expect("the store has it"), mole))
}

/// What the query was not told of is written before it is read again at all. So it does not show here which of the two
/// reads brings that.
#[tokio::test(flavor = "multi_thread")]
async fn a_query_that_was_not_ready_is_read_again_and_has_what_it_was_not_told_of_before() -> Result<()> {
    for was in [Was::Late, Was::Failed, Was::Refused] {
        let (harbour, beside, mole) = not_ready(was).await?;
        let quay = scope(&beside, harbour.ines, "The quay").await?;
        harbour.holds(&lacking("a scope held before"))?;
        let nets = harbour.task("Mend the nets").await?;
        let (search, is_read, mut reads) = (harbour.search(), Gate::default(), harbour.reads_as_the_daemon());
        let waits = is_read.clone();
        reads.tries = Arc::new(move |_| {
            let waits = waits.clone();
            Box::pin(async move { waits.opens().await })
        });
        let seen = Arc::clone(&reads.seen);
        harbour.keeps(&search, reads);
        stand(&search, NOT_OPEN).await;
        found(&harbour, "nets", [nets]).await;
        until("a sweep walks", || sweeps(&seen) > 0).await;
        let (next, on_nothing) = (MessagePriority::Next, MessageContext::default());
        let comment = ops::post_message(&harbour.alpha, harbour.ines, "Seven oars", next, on_nothing).await?;
        found(&harbour, "oars", [comment]).await;
        assert_eq!(words(&search), NOT_OPEN, "{was:?}");
        assert_eq!(harbour.holding("quay")?, [] as [String; 0]);
        assert_eq!(harbour.holding("lanterns")?, ["a scope held before"], "no scope is taken for gone");

        is_read.open();
        stand(&search, CURRENT).await;
        assert_eq!((harbour.holding("quay")?, harbour.holding("mole")?), (in_order([quay]), in_order([mole])));
        assert_eq!(harbour.holding("lanterns")?, [] as [String; 0], "what is gone is taken out by now");
        let pier = scope(&harbour.alpha, harbour.ines, "The pier").await?;
        found(&harbour, "pier", [pier]).await;
        assert_eq!(sweeps(&seen), 2, "{was:?}: a listener told of it");
    }
    Ok(())
}

/// Reads through which the try to read a query again never ends. The gate is open once it has begun, and what is held
/// weakly is there for as long as anything of the reads is.
fn never_answer(harbour: &Harbour) -> (ReadsBetween, Gate, Weak<()>) {
    let (mut reads, begins, held) = (harbour.reads_as_the_daemon(), Gate::default(), Arc::new(()));
    let (has_begun, are_held) = (begins.clone(), Arc::downgrade(&held));
    reads.tries = Arc::new(move |_| {
        let held = Arc::clone(&held);
        begins.open();
        Box::pin(async move {
            pending::<()>().await;
            drop(held);
        })
    });
    (reads, has_begun, are_held)
}

/// The one try goes on for as long as the service does, and ends with it.
#[tokio::test(flavor = "multi_thread")]
async fn a_query_that_never_answers_holds_no_round_up_and_is_let_go_at_the_stop() -> Result<()> {
    let (harbour, ..) = not_ready(Was::Refused).await?;
    let (search, (reads, tries, held)) = (harbour.search(), never_answer(&harbour));
    harbour.keeps(&search, reads);
    tries.opens().await;
    for n in 1..=3 {
        let nets = harbour.task(&format!("Mend net{n}")).await?;
        found(&harbour, &format!("net{n}"), [nets]).await;
    }
    assert_eq!(words(&search), NOT_OPEN);
    assert!(held.upgrade().is_some(), "the try goes on");
    search.stop();
    until("the try ends with the service", || held.upgrade().is_none()).await;
    harbour.is_let_go().await;
    Ok(())
}

/// The file of words is damaged. That shows only once the query is being read again, as another process holds the folder
/// until then.
#[tokio::test(flavor = "multi_thread")]
async fn a_query_that_is_being_read_again_is_let_go_as_the_worker_stops_for_good() -> Result<()> {
    let (harbour, ..) = not_ready(Was::Refused).await?;
    std::fs::create_dir_all(harbour.paths().search_dir())?;
    std::fs::write(harbour.paths().search_words_path(), "no database at all, ".repeat(100))?;
    let another = try_lock(&harbour.paths().search_lock())?;
    assert!(another.is_some());
    let (search, (reads, tries, held)) = (harbour.search(), never_answer(&harbour));
    harbour.keeps(&search, reads);
    tries.opens().await;
    assert!(held.upgrade().is_some(), "the try goes on");
    drop(another);
    stand(&search, (WordsLevel::Failed, Some(WhyNotLevel::Failed))).await;
    until("the try ends with the worker", || held.upgrade().is_none()).await;
    Ok(())
}

/// Each try ends by its bound or in a panic until the test has looked.
#[tokio::test(flavor = "multi_thread")]
async fn a_reading_of_a_query_that_takes_too_long_or_panics_is_tried_again() -> Result<()> {
    for panics in [false, true] {
        let (harbour, _, mole) = not_ready(Was::Refused).await?;
        let (search, answers, tries) = (harbour.search(), Gate::default(), Arc::new(AtomicUsize::new(0)));
        let mut reads = harbour.reads_as_the_daemon();
        let (does_answer, tried) = (answers.clone(), Arc::clone(&tries));
        reads.tries = Arc::new(move |now| {
            let ends = now == MomentOfATry::HasRead || does_answer.is_open();
            tried.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move {
                match ends {
                    true => {}
                    false if panics => panic!("a test has the reading of the query panic"),
                    false => pending().await,
                }
            })
        });
        let bounds = Bounds { longest_try: Duration::from_millis(200), ..bounds() };
        harbour.keeps_within(bounds, &search, reads);
        until("it is tried again and again", || tries.load(Ordering::SeqCst) >= 3).await;
        stand(&search, NOT_OPEN).await;
        answers.open();
        stand(&search, CURRENT).await;
        assert_eq!(harbour.holding("mole")?, in_order([mole]));
    }
    Ok(())
}

/// The query is read again once the first sweep walks, and that sweep goes on only after it.
#[tokio::test(flavor = "multi_thread")]
async fn a_sweep_in_which_a_query_becomes_whole_takes_nothing_out_and_another_follows_it() -> Result<()> {
    let (harbour, _, mole) = not_ready(Was::Late).await?;
    harbour.holds(&lacking("gone"))?;
    let (search, walks, has_read) = (harbour.search(), Gate::default(), Gate::default());
    let after_the_first: Arc<Mutex<Option<Vec<String>>>> = Arc::default();
    let mut reads = harbour.reads_as_the_daemon();
    let (waits, reads_it) = (walks.clone(), has_read.clone());
    reads.tries = Arc::new(move |now| {
        let (waits, reads_it) = (waits.clone(), reads_it.clone());
        Box::pin(async move {
            match now {
                MomentOfATry::Begins => waits.opens().await,
                MomentOfATry::HasRead => reads_it.open(),
            }
        })
    });
    let seen = Arc::clone(&reads.seen);
    let (begun, held, words_file) = (Arc::clone(&seen), Arc::clone(&after_the_first), harbour.paths());
    reads.lists = Box::new(move |of| {
        walks.open();
        if sweeps(&begun) == 1 && of == SearchedQuery::Intentions {
            has_read.holds_the_thread();
        }
        if sweeps(&begun) == 2 && of == SearchedQuery::ALL[0] {
            let holding = made_up::holding(&words_file.search_words_path(), "lanterns").expect("the file is read");
            *held.lock().expect("nothing panics with it") = Some(holding);
        }
        true
    });
    harbour.keeps(&search, reads);
    stand(&search, CURRENT).await;
    assert_eq!(sweeps(&seen), 2);
    let after_the_first = after_the_first.lock().expect("nothing panics with it").take();
    assert_eq!(after_the_first, Some(vec!["gone".to_owned()]), "the first took nothing out");
    assert_eq!((harbour.holding("lanterns")?, harbour.holding("mole")?), (vec![], in_order([mole])));
    Ok(())
}

/// Another process holds the folder until the query has been read again.
#[tokio::test(flavor = "multi_thread")]
async fn a_query_is_read_again_while_another_process_holds_the_folder() -> Result<()> {
    let (harbour, _, mole) = not_ready(Was::Failed).await?;
    std::fs::create_dir_all(harbour.paths().search_dir())?;
    let another = try_lock(&harbour.paths().search_lock())?;
    assert!(another.is_some());
    let (search, has_read, mut reads) = (harbour.search(), Gate::default(), harbour.reads_as_the_daemon());
    let reads_it = has_read.clone();
    reads.tries = Arc::new(move |now| {
        if now == MomentOfATry::HasRead {
            reads_it.open();
        }
        Box::pin(async {})
    });
    harbour.keeps(&search, reads);
    stand(&search, (WordsLevel::NotOpenYet, Some(WhyNotLevel::FolderHeld))).await;
    has_read.opens().await;
    assert_eq!(words(&search), (WordsLevel::NotOpenYet, Some(WhyNotLevel::FolderHeld)));
    drop(another);
    stand(&search, (WordsLevel::Behind, Some(WhyNotLevel::ViewInDoubt))).await;
    found(&harbour, "mole", [mole]).await;
    Ok(())
}
