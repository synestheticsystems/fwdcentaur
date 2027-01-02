use super::super::made_up::{in_order, lacking, model, until, Disk, Harbour, Moment, ReadsBetween, Then};
use super::super::LONGEST_SET;
use super::sweep::Walked;
use super::*;
use crate::search_modules::{embedding_model, TABLE_OPENED_BY};
use crate::search_records::made_up::retitle;
use crate::search_records::made_up::two::two;
use crate::services::search::heard::listen;
use crate::services::standing_queries::{rows_of, Asked, StandingQueries};
use ankurah::signals::SubscriptionGuard;
use ankurah::EntityId;
use anyhow::Result;
use fwd_core::model::RelationKind;
use fwd_core::ops::{self, CreateScope};
use fwd_core::project_graph::NodeGraph;
use fwd_core::search_contract::modules::vector_index::NearestVectors;
use fwd_search::keeping::search_index::handed_in::sweep::{Swept, DRIFT_ALLOWED};
use fwd_search::likeness::vector_table::VectorTable;
use fwd_search::SearchIndex;
use rusqlite::Connection;
use std::future::pending;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;
use tokio::task::block_in_place;
use SearchedQuery::{Relations, Scopes, Tasks};

/// How long a read may take here: no test of these has one that never ends.
const MINUTE: Duration = Duration::from_secs(60);

/// The two indexes in the folder of `harbour`, as the daemon opens them.
fn filling(harbour: &Harbour) -> Result<Filling<VectorTable>> {
    let paths = harbour.paths();
    let words = SearchIndex::open(&paths.search_words_path())?;
    Ok(Filling::of(words, VectorTable::open(&paths.search_vectors_path(), &embedding_model(), TABLE_OPENED_BY)))
}

/// What handles the ids that the tasks and the relations of `harbour` give, with what a test looks at beside it.
struct Handled {
    handling: Handling<ReadsBetween>,
    heard: Arc<Heard>,
    stop: Arc<Stop>,
    _listens: [SubscriptionGuard; 2],
}

fn handled(harbour: &Harbour, reads: ReadsBetween) -> Handled {
    handled_on(&Disk::default(), harbour, reads)
}

fn handled_on(disk: &Disk, harbour: &Harbour, reads: ReadsBetween) -> Handled {
    let (heard, stop) = (Arc::new(Heard::with_sets_of(LONGEST_SET)), Arc::new(Stop::not_set()));
    let listens =
        [listen(&harbour.queries.tasks, Tasks, &heard), listen(&harbour.queries.relations, Relations, &heard)];
    let room = Room::beside(harbour.paths().search_dir(), 1, disk.free());
    let reads = Arc::new(Lent::of(Reads::of(reads, Handle::current(), Arc::clone(&heard))));
    let handling = Handling::of(reads, Handle::current(), MINUTE, room, Arc::clone(&stop), Arc::clone(&heard));
    Handled { handling, heard, stop, _listens: listens }
}

async fn goes_on(_: Moment, _: SearchedId) -> Then {
    Then::GoesOn
}

/// The title is changed once, as the task's first reading comes to `moment`. No sweep runs, so the change is found by
/// the id that it puts down, or never.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_that_comes_while_its_record_is_read_is_found_by_a_later_round() -> Result<()> {
    for moment in [Moment::BeforeTheFields, Moment::AfterTheFields] {
        let harbour = Harbour::new().await?;
        let (alpha, is_changed) = (harbour.alpha.clone(), Arc::new(AtomicBool::new(false)));
        let reads = harbour.reads(move |now, SearchedId { of, id }| {
            let (alpha, is_changed) = (alpha.clone(), Arc::clone(&is_changed));
            async move {
                if of == Tasks && now == moment && !is_changed.swap(true, Ordering::Relaxed) {
                    retitle(&alpha, id, "Count the lamps").await.expect("the title is changed");
                }
                Then::GoesOn
            }
        });
        let Handled { mut handling, heard, _listens, .. } = handled(&harbour, reads);
        let mut filling = filling(&harbour)?;
        let task = harbour.task("Count the lanterns").await?;
        until("the changed title is found", || {
            if heard.len() > 0 {
                block_in_place(|| handling.round(&mut filling)).expect("a round");
            }
            harbour.holding("lamps").is_ok_and(|found| found == in_order([task]))
        })
        .await;
        assert_eq!(harbour.holding("lanterns")?, [] as [String; 0], "{moment:?}");
    }
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sweep_hands_in_what_the_queries_hold_and_takes_out_what_none_of_them_does() -> Result<()> {
    let harbour = Harbour::new().await?;
    let lanterns = harbour.task("Count the lanterns").await?;
    let nets = harbour.task("Mend the nets").await?;
    let via = serde_json::json!({});
    ops::link(&harbour.alpha, harbour.ines, RelationKind::RelatesTo, nets, lanterns, None, false, via).await?;
    let Handled { mut handling, .. } = handled(&harbour, harbour.reads(goes_on));
    let mut filling = filling(&harbour)?;
    filling.hand_in(&lacking("gone"))?;

    let walked = block_in_place(|| handling.sweep(&mut filling, DRIFT_ALLOWED, true))?;
    let tally = Tally { records_written: 2, relations_written: 1, ..Tally::default() };
    assert_eq!(walked, Walked { tally, ending: Ending::TookOut(Swept { records: 1, relations: 0 }) });
    assert_eq!(harbour.holding("lanterns")?, in_order([lanterns]));
    let again = block_in_place(|| handling.sweep(&mut filling, DRIFT_ALLOWED, true))?;
    let nothing = Walked { tally: Tally::default(), ending: Ending::TookOut(Swept { records: 0, relations: 0 }) };
    assert_eq!(again, nothing, "all of it is held by now");
    Ok(())
}

/// Why nothing may be taken for gone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Doubt {
    OfTheCaller,
    /// A query was marked for a removal before the sweep began.
    RowsLostBefore,
    /// It was marked while the sweep walked.
    RowsLostMeanwhile,
    /// An id was heard that its query does not hold.
    IdNotHeld,
}

/// In each case what is read is taken in, and what no query holds stands.
#[tokio::test(flavor = "multi_thread")]
async fn a_sweep_that_may_not_see_every_record_takes_in_what_it_reads_and_nothing_out() -> Result<()> {
    for doubt in [Doubt::OfTheCaller, Doubt::RowsLostBefore, Doubt::RowsLostMeanwhile, Doubt::IdNotHeld] {
        let harbour = Harbour::new().await?;
        let lanterns = harbour.task("Count the lanterns").await?;
        let walks: Arc<std::sync::OnceLock<Arc<Heard>>> = Arc::default();
        let marks = Arc::clone(&walks);
        let reads = harbour.reads(move |_, _| {
            if doubt == Doubt::RowsLostMeanwhile {
                marks.get().expect("the sweep walks").loses_rows(Tasks);
            }
            async { Then::GoesOn }
        });
        let Handled { mut handling, heard, _listens, .. } = handled(&harbour, reads);
        assert!(walks.set(Arc::clone(&heard)).is_ok());
        let mut filling = filling(&harbour)?;
        filling.hand_in(&lacking("gone"))?;
        match doubt {
            Doubt::RowsLostBefore => heard.loses_rows(Relations),
            Doubt::IdNotHeld => heard.hears(Tasks, [EntityId::random()], false, 1),
            Doubt::OfTheCaller | Doubt::RowsLostMeanwhile => {}
        }

        let walked = block_in_place(|| handling.sweep(&mut filling, DRIFT_ALLOWED, doubt != Doubt::OfTheCaller))?;
        assert_eq!((walked.tally.records_written, walked.ending), (1, Ending::Dropped), "{doubt:?}");
        let mut stands = in_order([lanterns]);
        stands.push("gone".to_owned());
        stands.sort();
        assert_eq!(harbour.holding("lanterns")?, stands, "{doubt:?}");
    }
    Ok(())
}

/// The scopes did not come by their rows in time, and hold some by now. A scope that the file holds stands.
#[tokio::test(flavor = "multi_thread")]
async fn a_sweep_without_a_query_that_was_not_ready_walks_the_others_and_takes_nothing_out() -> Result<()> {
    let two = two().await?;
    let quay = CreateScope { title: "The quay".into(), intention: "No boat waits".into(), ..Default::default() };
    ops::create_scope(&two.alpha, two.ines, quay).await?;
    let asked = Asked::of(&NodeGraph::new(two.node.clone()))?;
    let intentions = rows_of(&asked.intentions);
    let queries: StandingQueries = asked.settled(pending(), intentions, Duration::from_millis(1)).await?;
    let harbour = Harbour::with(two, queries)?;
    let lanterns = harbour.task("Count the lanterns").await?;
    let Handled { mut handling, heard, _listens, .. } = handled(&harbour, harbour.reads(goes_on));
    let mut filling = filling(&harbour)?;
    filling.hand_in(&lacking("a scope held before"))?;

    // One that such a query told of and does not hold is passed over: its rows may still come.
    heard.hears(Scopes, [EntityId::random()], false, 1);
    let walked = block_in_place(|| handling.sweep(&mut filling, DRIFT_ALLOWED, true))?;
    assert_eq!(walked.ending, Ending::Dropped);
    assert!(heard.lost_rows().is_empty());
    assert_eq!(harbour.holding("lanterns")?.len(), 2);
    assert!(harbour.holding("lanterns")?.contains(&lanterns.to_base64()));
    Ok(())
}

/// One task is made as the walk reads the only one there is, and another as that one is read in its turn, when the
/// walk has already looked for the last time at what was heard.
#[tokio::test(flavor = "multi_thread")]
async fn what_changes_while_a_sweep_walks_is_handed_in_through_it() -> Result<()> {
    let harbour = Harbour::new().await?;
    harbour.task("Count the lanterns").await?;
    let (alpha, ines, reads_begun) = (harbour.alpha.clone(), harbour.ines, Arc::new(AtomicUsize::new(0)));
    let reads = harbour.reads(move |moment, _| {
        let (alpha, reads_begun) = (alpha.clone(), Arc::clone(&reads_begun));
        async move {
            if moment == Moment::BeforeTheFields && reads_begun.fetch_add(1, Ordering::Relaxed) < 2 {
                super::super::made_up::task(&alpha, ines, "Trim the lamps").await.expect("a task is made");
            }
            Then::GoesOn
        }
    });
    let Handled { mut handling, heard, _listens, .. } = handled(&harbour, reads);
    let mut filling = filling(&harbour)?;
    let walked = block_in_place(|| handling.sweep(&mut filling, DRIFT_ALLOWED, true))?;
    assert_eq!(walked.ending, Ending::TookOut(Swept { records: 0, relations: 0 }));
    assert_eq!(heard.len(), 0, "nothing is left for a round");
    assert_eq!(harbour.holding("lamps")?.len(), 2);
    Ok(())
}

/// The disk fills up as the first, the second or the third task is read. The walk meets the first, and the other two are
/// made as the one before is read: the second is handed in with the walk, and the third after it, when nothing but the end
/// is left.
#[tokio::test(flavor = "multi_thread")]
async fn a_sweep_that_runs_out_of_room_takes_nothing_out() -> Result<()> {
    for fills_at in 1..=3 {
        let harbour = Harbour::new().await?;
        harbour.task("Count the nets").await?;
        let (disk, reads_begun) = (Disk::default(), Arc::new(AtomicUsize::new(0)));
        let (alpha, ines, fills, begun) = (harbour.alpha.clone(), harbour.ines, disk.clone(), Arc::clone(&reads_begun));
        let reads = harbour.reads(move |moment, _| {
            let (alpha, fills, begun) = (alpha.clone(), fills.clone(), Arc::clone(&begun));
            async move {
                if moment == Moment::BeforeTheFields {
                    let nth = begun.fetch_add(1, Ordering::Relaxed) + 1;
                    if nth < 3 {
                        super::super::made_up::task(&alpha, ines, "Mend the nets").await.expect("a task is made");
                    }
                    if nth == fills_at {
                        fills.is_full(true);
                    }
                }
                Then::GoesOn
            }
        });
        let Handled { mut handling, heard, _listens, .. } = handled_on(&disk, &harbour, reads);
        heard.forget_what_waits();
        let mut filling = filling(&harbour)?;
        filling.hand_in(&lacking("gone"))?;
        let ended = block_in_place(|| handling.sweep(&mut filling, DRIFT_ALLOWED, true));
        assert!(matches!(ended, Err(CutShort::NoRoom { .. })), "{fills_at}: {ended:?}");
        assert_eq!(harbour.holding("lanterns")?, ["gone"]);
        assert!(reads_begun.load(Ordering::Relaxed) >= fills_at);
    }
    Ok(())
}

/// The stop comes as the second of three is read. The first is handled, and the other two wait again.
#[tokio::test(flavor = "multi_thread")]
async fn a_round_that_is_stopped_or_that_the_file_fails_leaves_what_it_did_not_handle_to_be_put_back() -> Result<()> {
    let harbour = Harbour::new().await?;
    let (stops, reads_begun) = (Arc::new(std::sync::OnceLock::<Arc<Stop>>::new()), Arc::new(AtomicUsize::new(0)));
    let (to_stop, begun) = (Arc::clone(&stops), Arc::clone(&reads_begun));
    let reads = harbour.reads(move |moment, _| {
        if moment == Moment::BeforeTheFields && begun.fetch_add(1, Ordering::Relaxed) == 1 {
            to_stop.get().expect("a round runs").set();
        }
        // A read that is under way when the stop comes does not have to end.
        let is_stopped = to_stop.get().is_some_and(|stop| stop.is_set());
        async move {
            if is_stopped {
                pending::<()>().await;
            }
            Then::GoesOn
        }
    });
    let Handled { mut handling, heard, stop, _listens } = handled(&harbour, reads);
    assert!(stops.set(Arc::clone(&stop)).is_ok());
    let mut filling = filling(&harbour)?;
    let [a, b, c] =
        [harbour.task("Count the lanterns").await?, harbour.task("Mend them").await?, harbour.task("Trim them").await?];
    until("all three are heard", || heard.len() >= 3).await;

    let ended = block_in_place(|| handling.round(&mut filling));
    assert!(matches!(ended, Err(CutShort::Stopped)), "{ended:?}");
    handling.put_back_what_is_left();
    assert_eq!(reads_begun.load(Ordering::Relaxed), 2, "nothing more was read");
    let left: Vec<EntityId> = heard.take(IDS_IN_A_ROUND).ids().map(|id| id.id).collect();
    assert_eq!(left, [b, c]);
    assert_eq!(harbour.holding("lanterns")?, in_order([a]));

    // Another process writes the file for longer than a write waits.
    let Handled { mut handling, heard, _listens, .. } = handled(&harbour, harbour.reads(goes_on));
    heard.hears(Tasks, [b, c], false, 1);
    let another = Connection::open(harbour.paths().search_words_path())?;
    another.execute_batch("BEGIN IMMEDIATE")?;
    let ended = block_in_place(|| handling.round(&mut filling));
    assert!(matches!(ended, Err(CutShort::Filling(FillingError::SearchIndex(_)))), "{ended:?}");
    another.execute_batch("ROLLBACK")?;
    handling.put_back_what_is_left();
    assert_eq!(handling.failed().len(), 0, "the fault is none of its own");
    assert_eq!(heard.take(IDS_IN_A_ROUND).ids().map(|id| id.id).collect::<Vec<_>>(), [b, c]);
    Ok(())
}

/// The stop comes as the last record of all has been read, so nothing is left but the end.
#[tokio::test(flavor = "multi_thread")]
async fn a_sweep_that_has_walked_to_its_end_is_not_ended_once_the_stop_has_come() -> Result<()> {
    let harbour = Harbour::new().await?;
    harbour.task("Count the nets").await?;
    let stops = Arc::new(std::sync::OnceLock::<Arc<Stop>>::new());
    let to_stop = Arc::clone(&stops);
    let reads = harbour.reads(move |moment, _| {
        if moment == Moment::AfterTheFields {
            to_stop.get().expect("a sweep walks").set();
        }
        async { Then::GoesOn }
    });
    let Handled { mut handling, stop, _listens, .. } = handled(&harbour, reads);
    assert!(stops.set(stop).is_ok());
    let mut filling = filling(&harbour)?;
    filling.hand_in(&lacking("gone"))?;
    let ended = block_in_place(|| handling.sweep(&mut filling, DRIFT_ALLOWED, true));
    assert!(matches!(ended, Err(CutShort::Stopped)), "{ended:?}");
    assert_eq!(harbour.holding("lanterns")?, ["gone"], "nothing is taken out");
    Ok(())
}

/// One task cannot be read, in a round and in a sweep, and the write of another is refused. Each is told among those
/// that failed, the rest is handled, and both are taken in once they can be.
#[tokio::test(flavor = "multi_thread")]
async fn what_fails_for_itself_alone_keeps_nothing_else_back_and_is_taken_in_when_it_can_be() -> Result<()> {
    let harbour = Harbour::new().await?;
    let (unread, refused) = (harbour.task("Count the lanterns").await?, harbour.task("Sell the lanterns").await?);
    let other = harbour.task("Trim the lanterns").await?;
    let reads_again = Arc::new(AtomicBool::new(false));
    let can_be_read = Arc::clone(&reads_again);
    let reads = harbour.reads(move |_, SearchedId { id, .. }| {
        let is_read = id != unread || can_be_read.load(Ordering::Relaxed);
        async move {
            match is_read {
                true => Then::GoesOn,
                false => Then::IsNotRead,
            }
        }
    });
    let Handled { mut handling, heard, _listens, .. } = handled(&harbour, reads);
    let mut filling = filling(&harbour)?;
    let another = Connection::open(harbour.paths().search_words_path())?;
    another.execute_batch(&format!(
        "CREATE TRIGGER refused BEFORE INSERT ON record WHEN NEW.id = '{}'
         BEGIN SELECT RAISE(ABORT, 'refused by a test'); END",
        refused.to_base64()
    ))?;

    heard.hears(Tasks, [unread, refused, other], false, 1);
    let round = block_in_place(|| handling.round(&mut filling))?;
    assert_eq!(round, Tally { records_written: 1, failed: 2, ..Tally::default() });
    let walked = block_in_place(|| handling.sweep(&mut filling, DRIFT_ALLOWED, true))?;
    assert_eq!(walked.ending, Ending::TookOut(Swept { records: 0, relations: 0 }), "the sweep ends");
    assert_eq!((walked.tally.failed, handling.failed().len()), (2, 2));
    assert_eq!(harbour.holding("lanterns")?, in_order([other]));

    reads_again.store(true, Ordering::Relaxed);
    another.execute_batch("DROP TRIGGER refused")?;
    let tried = block_in_place(|| handling.try_failed(&mut filling))?;
    assert_eq!(tried, Tally { records_written: 2, recovered: 2, ..Tally::default() });
    assert_eq!(handling.failed().len(), 0);
    assert_eq!(harbour.holding("lanterns")?, in_order([unread, refused, other]));
    Ok(())
}

/// A vector stands under a project that its task has left, and every write that would mend it is refused. It is met by a
/// round and by the end of a sweep.
#[tokio::test(flavor = "multi_thread")]
async fn a_table_of_vectors_that_fails_is_closed_and_the_words_have_all_that_was_handed_in() -> Result<()> {
    for is_swept in [false, true] {
        let harbour = Harbour::new().await?;
        let (lanterns, nets) = (harbour.task("Count the lanterns").await?, harbour.task("Mend the nets").await?);
        harbour.holds_vectors(&model("counts", 1), &[(lanterns, "Count the lanterns")])?;
        harbour.has_the_vectors_fail("UPDATE", "UPDATE vector SET project = 'elsewhere'")?;
        let Handled { mut handling, heard, _listens, .. } = handled(&harbour, harbour.reads(goes_on));
        let mut filling = filling(&harbour)?;
        let asks = filling.vector_index_mut().asks();
        assert!(asks.state().is_ok());
        filling.hand_in(&lacking("gone"))?;

        heard.hears(Tasks, [lanterns, nets], false, 1);
        if is_swept {
            let walked = block_in_place(|| handling.sweep(&mut filling, DRIFT_ALLOWED, true))?;
            assert_eq!(walked.ending, Ending::TookOutUncounted);
            assert_eq!(harbour.holding("lanterns")?, in_order([lanterns]), "what is gone was taken out");
        } else {
            let tally = block_in_place(|| handling.round(&mut filling))?;
            assert_eq!(tally, Tally { records_written: 2, ..Tally::default() });
            assert!(harbour.holding("lanterns")?.contains(&lanterns.to_base64()));
        }
        assert_eq!((harbour.holding("nets")?, handling.failed().len()), (in_order([nets]), 0));
        assert!(filling.vector_index_mut().opening().is_err(), "swept: {is_swept}");
        let asked = asks.state().map_err(|why| why.to_string());
        assert!(asked.as_ref().is_err_and(|why| why.contains("refused by a test")), "{asked:?}");
    }
    Ok(())
}
