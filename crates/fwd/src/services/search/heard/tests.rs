use super::super::{IDS_IN_A_ROUND, LONGEST_SET};
use super::*;
use crate::services::standing_queries::StandingQueries;
use ankurah::policy::DEFAULT_CONTEXT;
use ankurah_commons::records::Title;
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;
use fwd_core::durable;
use fwd_core::model::{PrincipalKind, TaskView};
use fwd_core::ops::{self, CreateTask};
use fwd_core::project_graph::{NodeGraph, ProjectGraph};
use SearchedQuery::{Decisions, Messages, Tasks};

/// How long a test waits for what must come: it only detects what never does.
const MINUTE: Duration = Duration::from_secs(60);

fn some_ids<const N: usize>() -> [EntityId; N] {
    std::array::from_fn(|_| EntityId::random())
}

fn heard() -> Heard {
    Heard::with_sets_of(LONGEST_SET)
}

/// What a round would take now, all of it handled.
fn taken(heard: &Heard) -> Vec<(SearchedQuery, EntityId)> {
    heard.take(IDS_IN_A_ROUND).ids().map(|id| (id.of, id.id)).collect()
}

#[test]
fn a_round_takes_no_more_than_it_may_and_from_each_set_in_turn_in_the_order_the_ids_came() {
    let heard = heard();
    let messages: [EntityId; 100] = some_ids();
    let ([task, later_task], [decision]) = (some_ids(), some_ids());
    heard.hears(Messages, messages, false, 1);
    heard.hears(Tasks, [task, later_task, task], false, 1);
    heard.hears(Decisions, [decision], false, 1);

    let first = taken(&heard);
    assert_eq!(first.len(), IDS_IN_A_ROUND);
    let from_each =
        [(Messages, messages[0]), (Tasks, task), (Decisions, decision), (Messages, messages[1]), (Tasks, later_task)];
    assert_eq!(first[..5], from_each);
    let rest = first[5..].iter().copied().chain(taken(&heard));
    assert_eq!(rest.collect::<Vec<_>>(), messages[2..].iter().map(|id| (Messages, *id)).collect::<Vec<_>>());
    assert!(taken(&heard).is_empty());
}

#[test]
fn what_was_taken_and_not_handled_is_back_before_what_came_meanwhile() {
    let heard = heard();
    let [handled, in_hand, not_reached, meanwhile] = some_ids();
    heard.hears(Tasks, [handled, in_hand, not_reached], false, 1);
    let mut taken_out = heard.take(IDS_IN_A_ROUND);
    taken_out.first_is_done();
    assert_eq!(taken_out.first(), Some(SearchedId { of: Tasks, id: in_hand }));
    heard.hears(Tasks, [meanwhile, not_reached], false, 2);

    heard.put_back(taken_out);
    assert_eq!(taken(&heard), [in_hand, not_reached, meanwhile].map(|id| (Tasks, id)), "each of them once");
}

#[test]
fn an_id_that_comes_while_it_is_handled_waits_again() {
    let heard = heard();
    let [id] = some_ids();
    heard.hears(Tasks, [id], false, 1);
    let mut taken_out = heard.take(IDS_IN_A_ROUND);
    heard.hears(Tasks, [id], false, 2);
    taken_out.first_is_done();
    heard.put_back(taken_out);
    assert_eq!(taken(&heard), [(Tasks, id)]);
}

#[test]
fn a_set_that_passes_its_limit_is_emptied_and_a_sweep_is_owed_in_its_place() {
    let heard = Heard::with_sets_of(3);
    let ([message], ids) = (some_ids(), some_ids::<4>());
    heard.hears(Messages, [message], false, 1);
    heard.hears(Tasks, ids[..3].iter().copied(), false, 2);
    heard.hears(Tasks, [ids[0]], false, 2);
    assert!(!heard.take_owed_sweep(), "three wait, one of which came twice");
    heard.hears(Tasks, [ids[3]], false, 3);
    assert_eq!(taken(&heard), [(Messages, message)], "the other sets are as they were");

    assert_eq!(heard.waiting_since_ms(), Some(1), "the sweep that is owed still waits");
    heard.sleep(true, Some(Instant::now() + MINUTE));
    assert!(heard.take_owed_sweep());
    assert!(!heard.take_owed_sweep(), "it is owed once");
    assert_eq!(heard.waiting_since_ms(), None);
}

#[test]
fn what_was_dropped_is_lacking_until_a_sweep_has_ended_that_began_after_it() {
    let heard = Heard::with_sets_of(3);
    let overflows = || heard.hears(Tasks, some_ids::<4>(), false, 1);
    assert!(!heard.lacks_what_was_dropped());
    overflows();
    assert!(heard.lacks_what_was_dropped());
    heard.is_swept();
    assert!(heard.lacks_what_was_dropped(), "that sweep began before it");

    assert!(heard.take_owed_sweep());
    assert!(heard.lacks_what_was_dropped(), "the sweep has only begun");
    overflows();
    heard.is_swept();
    assert!(heard.lacks_what_was_dropped(), "more was dropped as it walked");
    assert!(heard.take_owed_sweep());
    heard.is_swept();
    assert!(!heard.lacks_what_was_dropped());
}

#[test]
fn what_goes_back_into_a_full_set_owes_a_sweep_too() {
    let heard = Heard::with_sets_of(3);
    let (first, meanwhile) = (some_ids::<3>(), some_ids::<3>());
    heard.hears(Tasks, first, false, 1);
    let taken_out = heard.take(IDS_IN_A_ROUND);
    heard.hears(Tasks, meanwhile, false, 2);
    heard.put_back(taken_out);
    assert!(heard.take_owed_sweep());
    assert!(taken(&heard).len() <= 3);
}

#[test]
fn the_time_is_that_of_the_first_that_came_since_nothing_waited() {
    let heard = heard();
    let [a, b, c] = some_ids();
    assert_eq!(heard.waiting_since_ms(), None);
    heard.hears(Tasks, [a], false, 10);
    heard.hears(Messages, [b], false, 20);
    assert_eq!(heard.waiting_since_ms(), Some(10));

    let taken_out = heard.take(IDS_IN_A_ROUND);
    assert_eq!(heard.waiting_since_ms(), None);
    heard.hears(Tasks, [c], false, 30);
    assert_eq!(heard.waiting_since_ms(), Some(30));
    heard.put_back(taken_out);
    assert_eq!(heard.waiting_since_ms(), Some(10), "what went back has waited since then");
}

#[test]
fn a_sleep_ends_at_once_for_what_came_before_it() {
    let heard = heard();
    let sleep_ends_early = |for_ids| {
        let until = Instant::now() + MINUTE;
        heard.sleep(for_ids, Some(until));
        Instant::now() < until
    };
    heard.hears(Tasks, some_ids::<1>(), false, 1);
    assert!(sleep_ends_early(true), "an id waits");
    heard.wake();
    assert!(sleep_ends_early(false), "the worker was woken");
    heard.hears(Tasks, [], true, 1);
    assert!(sleep_ends_early(false), "a query lost rows");

    let until = Instant::now() + Duration::from_millis(20);
    heard.sleep(false, Some(until));
    assert!(Instant::now() >= until, "each wakes it once, and an id does not where none can be handled");
}

#[test]
fn a_sleep_is_ended_by_what_comes_during_it() {
    let heard = Arc::new(heard());
    let until = Instant::now() + MINUTE;
    for comes in [|heard: &Heard| heard.wake(), |heard: &Heard| heard.hears(Tasks, some_ids::<1>(), false, 1)] {
        let sleeps = Arc::clone(&heard);
        let sleeper = std::thread::spawn(move || sleeps.sleep(true, Some(until)));
        // Time for it to fall asleep. Where it has not, it finds what came as it looks, which passes too.
        std::thread::sleep(Duration::from_millis(50));
        comes(&heard);
        sleeper.join().expect("it slept");
        assert!(Instant::now() < until);
    }
}

/// Through a real query: what is made and what is edited in its title alone is put down, a record that is
/// given as removed is not, and its query is marked.
#[tokio::test(flavor = "multi_thread")]
async fn a_listener_puts_down_what_was_made_or_changed_and_marks_its_query_for_what_was_removed() -> Result<()> {
    let node = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
    let ctx = node.context_async(DEFAULT_CONTEXT).await?;
    let graph = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "harbour").await?;
    let ines = ops::ensure_principal(&graph, "ines", "Ines", PrincipalKind::Human, None).await?;
    let task = async |title: &str| {
        ops::create_task(&graph, ines, CreateTask { title: title.into(), ..Default::default() }).await
    };
    let edited = task("Count the lanterns").await?;
    let queries = StandingQueries::open(&NodeGraph::new(ctx)).await?;
    let heard = Arc::new(heard());
    let _listens = listen(&queries.tasks, Tasks, &heard);

    let made = task("Paint the quay").await?;
    let view: TaskView = graph.get(edited).await?;
    let trx = graph.begin();
    trx.edit_part::<Title>(&view).await?.title()?.set(&"Count the lamps".to_string())?;
    trx.commit().await?;
    assert!(comes_to(&heard, &[made, edited]).await, "both are put down");
    assert!(heard.lost_rows().is_empty());

    // The node lets its queries go, which gives each of their records as removed.
    node.reset().await?;
    let deadline = Instant::now() + MINUTE;
    while heard.lost_rows() != [Tasks] {
        assert!(Instant::now() < deadline, "the query is marked");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(taken(&heard).is_empty(), "nothing that was removed is put down");
    heard.loses_rows(Decisions);
    assert_eq!(heard.lost_rows(), [Tasks, Decisions], "the worker marks a query by itself too");
    Ok(())
}

/// Whether each of `ids` is put down within a minute, by whatever else it stands beside.
async fn comes_to(heard: &Heard, ids: &[EntityId]) -> bool {
    let (deadline, mut came) = (Instant::now() + MINUTE, Vec::new());
    while Instant::now() < deadline {
        came.extend(taken(heard).into_iter().map(|(_, id)| id));
        if ids.iter().all(|id| came.contains(id)) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    false
}
