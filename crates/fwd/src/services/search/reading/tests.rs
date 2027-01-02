use super::super::{IDS_IN_A_ROUND, LONGEST_SET};
use super::*;
use crate::search_records::made_up::remembered;
use crate::search_records::made_up::two::{two, Two};
use crate::services::search::heard::{listen, Heard};
use crate::services::standing_queries::{rows_of, Asked};
use ankurah::error::RetrievalError;
use anyhow::{bail, Result};
use fwd_core::memories::{self, Occasion, Touch};
use fwd_core::model::{MessagePriority, PrincipalKind, RelationKind};
use fwd_core::ops::{self, CreateDecision, CreateScope, CreateTask, MessageContext};
use fwd_core::project_graph::ProjectGraph;
use fwd_core::{durable, intentions};
use fwd_search::keeping::search_index::handed_in::record::{RecordFields, VersionedRecord};
use fwd_search::keeping::search_index::handed_in::relation::VersionedRelation;
use serde_json::json;
use std::collections::HashSet;
use std::future::pending;
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};
use SearchedQuery::{Decisions, Intentions, Messages, Relations, Scopes, Tasks};

/// How long a test waits for what must come: it only detects what never does.
const MINUTE: Duration = Duration::from_secs(60);

async fn task(graph: &ProjectGraph, by: EntityId, title: &str) -> Result<EntityId> {
    ops::create_task(graph, by, CreateTask { title: title.into(), ..Default::default() }).await
}

async fn intention(graph: &ProjectGraph, by: EntityId, title: &str) -> Result<EntityId> {
    Ok(intentions::create(graph, by, title, "Whoever comes in at night sees it".into(), None).await?.0.id())
}

/// What `id` is read into. A read of the store has to be waited for, so none is made: the reading ends the first
/// time it is asked.
fn read_without_the_store(reader: &FromStandingQueries, id: SearchedId) -> Result<HandedIn> {
    let Some(begun) = reader.at_version(id) else { bail!("no {} holds {id:?}", id.of) };
    match pin!(reader.read(begun)).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(read) => Ok(read?),
        Poll::Pending => bail!("the reading of {id:?} waits for the store"),
    }
}

fn the_record(read: &HandedIn) -> VersionedRecord<'_> {
    match read {
        HandedIn::Record(record) => record.versioned(),
        other => panic!("a record: {other:?}"),
    }
}

fn the_relation(read: &HandedIn) -> VersionedRelation<'_> {
    match read {
        HandedIn::Relation(relation) => relation.versioned(),
        other => panic!("a relation: {other:?}"),
    }
}

/// One record of each kind that is searched, a relation, and a task of the other project: each is among what its
/// query holds, and is read into a record of its kind under its own project.
#[tokio::test(flavor = "multi_thread")]
async fn an_id_of_each_query_is_read_into_what_the_search_index_takes_with_no_read_of_the_store() -> Result<()> {
    let Two { node, alpha, beta, ines, omar } = two().await?;
    let lanterns = task(&alpha, ines, "Count the lanterns").await?;
    let nets = task(&beta, omar, "Mend the nets").await?;
    let quay = CreateScope { title: "The quay".into(), intention: "No boat waits".into(), ..Default::default() };
    let quay = ops::create_scope(&alpha, ines, quay).await?;
    let noon = "Lanterns are counted at noon.".to_string();
    let noon = CreateDecision { title: "Counting".into(), decision: noon, ..Default::default() };
    let noon = ops::create_decision(&alpha, ines, noon).await?;
    let on_the_task = MessageContext { task_id: Some(lanterns), ..Default::default() };
    let twelve = ops::post_message(&alpha, ines, "There are twelve", MessagePriority::Next, on_the_task).await?;
    let boats = intention(&alpha, ines, "Boats find the quay").await?;
    let via = json!({});
    let serves = ops::link(&alpha, ines, RelationKind::RelatesTo, lanterns, boats, None, false, via).await?;

    let node = NodeGraph::new(node);
    let reader = FromStandingQueries::of(node.clone(), &StandingQueries::open(&node).await?);
    let read = |of, id| {
        assert!(reader.all(of)?.contains(&id), "{of}");
        read_without_the_store(&reader, SearchedId { of, id })
    };

    for (of, id, project) in [
        (Tasks, lanterns, &alpha),
        (Tasks, nets, &beta),
        (Scopes, quay, &alpha),
        (Decisions, noon, &alpha),
        (Messages, twelve, &alpha),
        (Intentions, boats, &alpha),
    ] {
        let read = read(of, id)?;
        let record = the_record(&read);
        assert_eq!((record.id, record.project), (&*id.to_base64(), &*project.record().to_base64()), "{of}");
        let found = match (of, record.fields) {
            (Tasks, RecordFields::Task { title, .. })
            | (Scopes, RecordFields::Scope { title, .. })
            | (Decisions, RecordFields::Decision { title, .. })
            | (Messages, RecordFields::Message { text: title, .. })
            | (Intentions, RecordFields::Intention { title, .. }) => title,
            (_, other) => panic!("a record of the {of}: {other:?}"),
        };
        let wanted = match id {
            id if id == lanterns => "Count the lanterns",
            id if id == nets => "Mend the nets",
            id if id == quay => "The quay",
            id if id == noon => "Counting",
            id if id == twelve => "There are twelve",
            _ => "Boats find the quay",
        };
        assert_eq!(found, wanted);
    }
    let read = read(Relations, serves)?;
    let relation = the_relation(&read);
    let (from, to) = (lanterns.to_base64(), boats.to_base64());
    assert_eq!((relation.kind, relation.from, relation.to), ("relates_to", &*from, &*to));

    let nobodys = SearchedId { of: Tasks, id: EntityId::random() };
    assert!(reader.at_version(nobodys).is_none(), "no query holds it");
    Ok(())
}

/// A touch of a memory names the work it bore on, by a mention that starts at a relation. A message's mention
/// of the same task starts at a record.
#[tokio::test(flavor = "multi_thread")]
async fn a_mention_that_starts_at_a_relation_is_nothing_to_hand_in_and_is_known_without_the_store() -> Result<()> {
    let Two { node, alpha, ines, .. } = two().await?;
    let lanterns = task(&alpha, ines, "Count the lanterns").await?;
    let (nora, memory) = remembered(&alpha).await?;
    let words = format!("the count in [[{}]]", lanterns.to_base64());
    let occasion = Occasion { words: &words, scope: None, at: fwd_core::now_ms() };
    let touches = memories::touch(&alpha, &nora, &[memory], occasion).await?;
    let [Touch::Written(touch)] = &touches[..] else { bail!("one touch written: {touches:?}") };
    let (on_nothing, next) = (MessageContext::default(), MessagePriority::Next);
    let message = ops::post_message(&alpha, ines, &format!("See {words}"), next, on_nothing).await?;
    let mention_of = async |from| -> Result<SearchedId> {
        match &alpha.relations_from(from, Some(RelationKind::Mention)).await?[..] {
            [mention] => Ok(SearchedId { of: Relations, id: mention.id() }),
            several => bail!("one mention: {several:?}"),
        }
    };
    let (by_the_touch, by_the_message) = (mention_of(touch.id()).await?, mention_of(message).await?);

    let node = NodeGraph::new(node);
    let reader = FromStandingQueries::of(node.clone(), &StandingQueries::open(&node).await?);
    assert!(matches!(read_without_the_store(&reader, by_the_touch)?, HandedIn::Nothing));
    let read = read_without_the_store(&reader, by_the_message)?;
    assert_eq!(the_relation(&read).from, message.to_base64());
    Ok(())
}

/// The memory was there before the queries opened, and another is made while the listeners stand.
#[tokio::test(flavor = "multi_thread")]
async fn a_memory_is_in_what_no_query_holds_and_no_listener_puts_down() -> Result<()> {
    let Two { node, alpha, beta, ines, omar } = two().await?;
    let before = remembered(&alpha).await?.1 .0.id();
    let boats = intention(&alpha, ines, "Boats find the quay").await?;
    let node = NodeGraph::new(node);
    let queries = StandingQueries::open(&node).await?;
    let reader = FromStandingQueries::of(node, &queries);
    assert_eq!(reader.all(Intentions)?, [boats]);
    for of in SearchedQuery::ALL {
        assert!(!reader.all(of)?.contains(&before), "{of}");
    }

    let heard = Arc::new(Heard::with_sets_of(LONGEST_SET));
    let intentions = queries.intentions.query().expect("it is open");
    let _listen = [
        listen(&queries.messages, Messages, &heard),
        listen(&queries.tasks, Tasks, &heard),
        listen(&queries.relations, Relations, &heard),
        listen(&queries.decisions, Decisions, &heard),
        listen(queries.scopes.query().expect("it is open"), Scopes, &heard),
        listen(intentions, Intentions, &heard),
    ];
    let meanwhile = remembered(&beta).await?.1 .0.id();
    // Told after the memory, by the one query that a memory could be taken for one of.
    let after = intention(&beta, omar, "The nets hold").await?;
    let (deadline, mut came) = (Instant::now() + MINUTE, HashSet::new());
    while !came.contains(&after) {
        assert!(Instant::now() < deadline, "the intention is put down");
        came.extend(heard.take(IDS_IN_A_ROUND).ids().map(|id| id.id));
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(!came.contains(&meanwhile) && !came.contains(&before));
    Ok(())
}

/// The scopes come by their rows only after the wait for them has ended, and the node refuses the query of
/// intentions. Neither gives a list of what there is. A row that the first has is read all the same.
#[tokio::test(flavor = "multi_thread")]
async fn a_query_that_was_not_ready_gives_no_list_and_still_gives_the_records_it_holds() -> Result<()> {
    let Two { node, alpha, ines, .. } = two().await?;
    let quay = CreateScope { title: "The quay".into(), intention: "No boat waits".into(), ..Default::default() };
    let quay = ops::create_scope(&alpha, ines, quay).await?;
    let node = NodeGraph::new(node);
    let mut asked = Asked::of(&node)?;
    asked.intentions = Err(RetrievalError::Other("no intention is defined here".into()));
    let intentions = rows_of(&asked.intentions);
    let queries = asked.settled(pending(), intentions, Duration::from_millis(1)).await?;
    let scopes = queries.scopes.query().expect("it is open");
    scopes.wait_initialized().await?;
    assert_eq!(scopes.ids(), [quay], "it looks whole by now");

    let reader = FromStandingQueries::of(node, &queries);
    assert_eq!(reader.all(Scopes), Err(NotHeld(Scopes)));
    assert_eq!(reader.all(Intentions), Err(NotHeld(Intentions)));
    assert_eq!(reader.all(Tasks), Ok(vec![]), "the others give theirs");
    let read = read_without_the_store(&reader, SearchedId { of: Scopes, id: quay })?;
    assert_eq!(the_record(&read).id, quay.to_base64());
    assert!(reader.at_version(SearchedId { of: Intentions, id: quay }).is_none());
    Ok(())
}

/// A node that is reset lets the rows of its queries go. They then give no list, and not an empty one, by which
/// everything would seem to be gone.
#[tokio::test(flavor = "multi_thread")]
async fn a_query_whose_node_was_reset_gives_no_list_in_place_of_an_empty_one() -> Result<()> {
    let store = ankurah_storage_sqlite::SqliteStorageEngine::open_in_memory().await?;
    let store = durable::open(store).await?;
    let ctx = store.context_async(ankurah::policy::DEFAULT_CONTEXT).await?;
    let graph = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "harbour").await?;
    let ines = ops::ensure_principal(&graph, "ines", "Ines", PrincipalKind::Human, None).await?;
    let lanterns = task(&graph, ines, "Count the lanterns").await?;
    let node = NodeGraph::new(ctx);
    let queries = StandingQueries::open(&node).await?;
    let reader = FromStandingQueries::of(node, &queries);
    assert_eq!(reader.all(Tasks)?, [lanterns]);

    store.reset().await?;
    assert!(queries.tasks.ids().is_empty(), "its rows are gone");
    assert_eq!(reader.all(Tasks), Err(NotHeld(Tasks)));
    Ok(())
}
