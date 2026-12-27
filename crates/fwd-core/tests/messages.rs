//! A message as one entity of four components (`fwd_core::messages`): fwd's `Placement`, which names its
//! project, the Commons' `Message` and `Created`, and fwd's `MessageRouting`. A read of the whole message
//! finds only one that carries them all, and says nothing of any other, so one that is about nothing,
//! answers nothing and was never edited or resolved carries each of them all the same, and each of the
//! five reads finds it: a list of its project's, a read by its id, one followed from another project, a
//! live query, and the live read of the records a page names. A message of another project is neither
//! made nor changed. A list of messages ends on the id, since a store hands them out in no order, and
//! the reads by what a message answers hold on a store too large to read whole. That each maker makes a
//! message by one event is tested with the makers of the other records (record.rs).

mod common;
#[path = "common/message.rs"]
mod message;

use ankurah::changes::ChangeSet;
use ankurah::signals::{Peek, Subscribe};
use ankurah::types::BaseComponent;
use ankurah::{policy::DEFAULT_CONTEXT, Context, EntityId, LiveQuery, View};
use ankurah_commons::messaging::Message;
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;
use fwd_core::durable;
use fwd_core::messages::MessageParts;
use fwd_core::model::{MessagePriority, MessageRouting, MessageStatus, PlacementView, PrincipalKind};
use fwd_core::ops::{self, MessageContext};
use fwd_core::project_graph::{Followed, NodeGraph, ProjectGraph, ProjectGraphError, RecordViews};
use std::collections::BTreeSet;
use std::time::Duration;
use tokio::sync::mpsc;

/// A message as a read takes it whole: its placement beside the views every message carries.
type Whole = (PlacementView, MessageParts);

/// alpha, whose person is Ines, and beta, whose person is Omar, over one store, and the node's context,
/// through which a test reads one component alone.
struct Two {
    node: Context,
    alpha: ProjectGraph,
    beta: ProjectGraph,
    ines: EntityId,
    omar: EntityId,
}

async fn two_over(store: SqliteStorageEngine) -> Result<Two> {
    let node = durable::open(store).await?.context_async(DEFAULT_CONTEXT).await?;
    let alpha = ProjectGraph::ensure(node.clone(), uuid::Uuid::new_v4(), "alpha").await?;
    let beta = ProjectGraph::ensure(node.clone(), uuid::Uuid::new_v4(), "beta").await?;
    let ines = ops::ensure_principal(&alpha, "ines", "Ines", PrincipalKind::Human, None).await?;
    let omar = ops::ensure_principal(&beta, "omar", "Omar", PrincipalKind::Human, None).await?;
    Ok(Two { node, alpha, beta, ines, omar })
}

async fn two() -> Result<Two> {
    two_over(SqliteStorageEngine::open_in_memory().await?).await
}

/// `text` posted by `by` in `graph`'s project, on nothing, answering `reply_to` when one is given.
async fn posted(graph: &ProjectGraph, by: EntityId, text: &str, reply_to: Option<EntityId>) -> Result<EntityId> {
    let mc = MessageContext { reply_to, ..Default::default() };
    ops::post_message(graph, by, text, MessagePriority::Next, mc).await
}

/// The ids of what was `read`.
fn ids<R: RecordViews>(read: &[R]) -> BTreeSet<EntityId> {
    read.iter().map(|read| read.own().id()).collect()
}

/// The ids of the messages `query` holds now.
fn held(query: &LiveQuery<Whole>) -> BTreeSet<EntityId> {
    ids(&query.peek())
}

/// The text of the message `id`, read as the one component that holds it.
async fn said(node: &Context, id: EntityId) -> Result<String> {
    Ok(ops::text(node.get::<Message>(id).await?.content())?)
}

/// A store knows fwd's own component on a message by its label, by which every message it holds carries
/// it, and no read by another label finds one of them.
#[test]
fn fwds_component_on_a_message_is_known_to_a_store_as_message() {
    assert_eq!(MessageRouting::descriptor().label, "message");
}

/// A message that is about nothing, answers nothing and was never edited or resolved is found by the five
/// reads, and so are a reply, one that was edited, one resolved, and one made active again; and as many
/// messages are found whole as by fwd's own component, which every message carries by being one.
#[tokio::test]
async fn a_message_is_found_by_the_five_reads_whatever_it_leaves_out() -> Result<()> {
    let t = two().await?;
    let bare = posted(&t.alpha, t.ines, "Is the retry capped?", None).await?;
    let reply = posted(&t.alpha, t.ines, "At two seconds.", Some(bare)).await?;
    let edited = posted(&t.alpha, t.ines, "Is the backof doubled?", None).await?;
    ops::edit_message(&t.alpha, t.ines, edited, "Is the backoff doubled?").await?;
    let resolved = posted(&t.alpha, t.ines, "Name the page.", None).await?;
    ops::resolve_message(&t.alpha, t.ines, resolved).await?;
    let active_again = posted(&t.alpha, t.ines, "Draw the panel.", None).await?;
    ops::resolve_message(&t.alpha, t.ines, active_again).await?;
    ops::unresolve_message(&t.alpha, t.ines, active_again).await?;
    let theirs = posted(&t.beta, t.omar, "Is the retry capped?", None).await?;

    let ours = BTreeSet::from([bare, reply, edited, resolved, active_again]);
    assert_eq!(ids(&t.alpha.all::<Whole>().await?), ours, "listed, and not beta's");
    let open: Vec<Whole> = t.alpha.fetch(format!("status = '{}'", MessageStatus::Active).as_str()).await?;
    assert_eq!(ids(&open), BTreeSet::from([bare, reply, edited, active_again]), "selected");
    for id in &ours {
        let (placement, (message, ..)): Whole = t.alpha.get(*id).await?;
        assert_eq!((placement.id(), message.content()?), (*id, said(&t.node, *id).await?), "read by its id");
        let followed = t.beta.follow::<Whole>(*id).await?;
        assert!(matches!(followed, Followed::Held { record, .. } if record == *id), "followed from beta");
    }
    let project = t.alpha.query_all::<Whole>()?;
    project.wait_initialized().await?;
    assert_eq!(held(&project), ours, "held by the project's live query");
    let named = t.alpha.follow_live::<Whole>(&BTreeSet::from([bare, theirs]))?;
    named.live().wait_initialized().await?;
    assert_eq!(held(named.live()), BTreeSet::from([bare, theirs]), "held by the live read of those a page names");

    let marked = t.node.fetch::<MessageRouting>("true").await?;
    let whole = NodeGraph::new(t.node.clone()).all::<Whole>().await?;
    assert_eq!((marked.len(), whole.len()), (ours.len() + 1, ours.len() + 1), "as many by what marks a message");
    Ok(())
}

/// The live read of the records a page names holds a message of another project whole: it hears an edit
/// of its text, which is in a component that names no project, and gives the message up once the page no
/// longer names it.
#[tokio::test]
async fn a_page_that_names_another_projects_message_hears_it_edited_and_gives_it_up() -> Result<()> {
    let t = two().await?;
    let theirs = posted(&t.beta, t.omar, "Is the retry capped?", None).await?;
    let ours = posted(&t.alpha, t.ines, "Name the page.", None).await?;
    let named = t.alpha.follow_live::<Whole>(&BTreeSet::from([theirs]))?;
    named.live().wait_initialized().await?;
    let (tx, mut heard) = mpsc::unbounded_channel();
    let _hearing = named.live().subscribe(move |changes: ChangeSet<Whole>| {
        for (placement, (message, ..)) in changes.updated() {
            let _ = tx.send((placement.id(), message.content().unwrap_or_default()));
        }
    });
    ops::edit_message(&t.beta, t.omar, theirs, "Is the retry capped at 30s?").await?;
    // The minute only detects a change that never comes.
    let change = tokio::time::timeout(Duration::from_secs(60), heard.recv()).await?;
    assert_eq!(change, Some((theirs, "Is the retry capped at 30s?".to_string())));

    named.follow_ids(&BTreeSet::from([ours]))?;
    named.live().wait_initialized().await?;
    assert_eq!(held(named.live()), BTreeSet::from([ours]), "given up with its id");
    Ok(())
}

/// One project's transaction neither makes a message that names another project nor changes a component of
/// that project's message, and one dropped after such a refusal, as a command's is, leaves nothing it had
/// staged: not the message it made, nor its changes to two components of its own project's.
#[tokio::test]
async fn a_message_of_another_project_is_neither_made_nor_changed_and_the_transaction_leaves_nothing() -> Result<()> {
    let t = two().await?;
    let ours = posted(&t.alpha, t.ines, "Name the page.", None).await?;
    let theirs = posted(&t.beta, t.omar, "Draw the panel.", None).await?;
    let (our_placement, _): Whole = t.alpha.get(ours).await?;
    let (their_placement, _): Whole = t.beta.get(theirs).await?;

    let trx = t.alpha.begin();
    let refused = trx.create(&message::by_hand(t.beta.project(), t.omar, 1, "Never made")).await;
    let refused = refused.map(|_| ()).expect_err("it names beta");
    assert!(
        matches!(refused, ProjectGraphError::OtherProject { named, .. } if named == t.beta.record()),
        "{refused:?}"
    );
    trx.create(&message::by_hand(t.alpha.project(), t.ines, 1, "Never made")).await?;
    trx.edit_part::<Message>(&our_placement).await?.content()?.replace("Reworded")?;
    trx.edit_part::<MessageRouting>(&our_placement).await?.status()?.set(&MessageStatus::Resolved)?;
    let refused = trx.edit_part::<Message>(&their_placement).await.map(|_| ()).expect_err("beta's message");
    assert!(matches!(refused, ProjectGraphError::OfAnotherProject { record, .. } if record == theirs), "{refused:?}");
    drop(trx);

    let listed = (ids(&t.alpha.all::<Whole>().await?), ids(&t.beta.all::<Whole>().await?));
    assert_eq!(listed, (BTreeSet::from([ours]), BTreeSet::from([theirs])), "no message was made");
    let (_, (_, _, routing)): Whole = t.alpha.get(ours).await?;
    assert_eq!((said(&t.node, ours).await?.as_str(), routing.status()?), ("Name the page.", MessageStatus::Active));
    assert_eq!(said(&t.node, theirs).await?, "Draw the panel.");
    Ok(())
}

/// The messages about a record come oldest first, and those written in one millisecond by their ids,
/// whichever was made first.
#[tokio::test]
async fn messages_written_in_one_millisecond_are_listed_by_their_ids() -> Result<()> {
    let t = two().await?;
    let root = posted(&t.alpha, t.ines, "Is the retry capped?", None).await?;
    let written = async |at: i64| -> Result<EntityId> {
        let (placement, mut said, created, routing) = message::by_hand(t.alpha.project(), t.ines, at, "Yes.");
        said.thread = Some(ankurah::Ref::new(root));
        let trx = t.alpha.begin();
        let id = trx.create(&(placement, said, created, routing)).await?.0.id();
        trx.commit().await?;
        Ok(id)
    };
    let last = written(9).await?;
    // As many as it takes for their ids to come in another order than the ids' texts, by which SQLite's
    // engine happens to hand records out: a list that left the tie to the store would then show it.
    let mut alike: Vec<EntityId> = Vec::new();
    while alike.len() < 6 || alike.is_sorted_by_key(|id| id.to_base64()) {
        alike.push(written(1).await?);
        alike.sort();
    }
    let listed = ops::messages_about(&t.alpha, "thread", root).await?;
    let listed: Vec<EntityId> = listed.iter().map(|(placement, _)| placement.id()).collect();
    assert_eq!(listed, [alike, vec![last]].concat());
    Ok(())
}

/// The messages of a thread, and the answers to a question, read once and live, are found on a store that
/// holds more records than one statement takes values (`common`), where a read of every message fails.
#[tokio::test]
async fn a_thread_and_the_answers_to_a_question_are_read_on_a_store_too_large_to_read_whole() -> Result<()> {
    let (store, cap) = common::store_to_cap().await?;
    let t = two_over(store).await?;
    let question = posted(&t.alpha, t.ines, "Is the retry capped?", None).await?;
    let first = posted(&t.beta, t.omar, "At two seconds.", Some(question)).await?;
    let second = posted(&t.beta, t.omar, "And doubled.", Some(first)).await?;
    let trx = t.alpha.begin();
    for n in 0..common::VALUES_PER_STATEMENT {
        trx.create(&message::by_hand(t.alpha.project(), t.ines, i64::from(n), "a remark")).await?;
    }
    trx.commit().await?;
    cap.lower().await?;
    let refused = t.alpha.all::<Whole>().await.map(|all| all.len()).expect_err("more than one read takes");
    assert!(refused.to_string().contains("too many SQL variables"), "{refused}");

    let answers = BTreeSet::from([first, second]);
    assert_eq!(ids(&ops::messages_about(&t.alpha, "thread", question).await?), answers, "the thread");
    assert_eq!(ids(&ops::messages_about(&t.alpha, "reply_to", question).await?), BTreeSet::from([first]));
    assert_eq!(ids(&t.alpha.answers_to(question).await?), answers, "the answers");
    let thread = t.alpha.query_messages_about("thread", question)?;
    thread.wait_initialized().await?;
    assert_eq!((held(&thread), thread.error().value().is_none()), (answers.clone(), true), "the thread, live");
    let live = t.alpha.query_answers_to(question)?;
    live.wait_initialized().await?;
    assert_eq!((ids(&live.peek()), live.error().value().is_none()), (answers, true), "the answers, live");
    Ok(())
}
