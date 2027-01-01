//! A message as one entity of four components (`fwd_core::messages`): fwd's `Placement`, which names
//! its project, the Commons' `Message` and `Created`, and fwd's `MessageRouting`. A read of the whole
//! message finds only one that carries them all, and says nothing of any other, so one that is about
//! nothing, answers nothing and was never edited or resolved carries each of them all the same, and
//! each of the five reads finds it: a list of its project's, a read by its id, one followed from
//! another project, a live query, and the live read of the records a page names. A message of another
//! project is neither made nor changed. The Commons' `Edited` and `Closed` come to a message at its
//! first edit and its first resolving, each once, and a look for its last edit that could not tell is an
//! error. Two edits of a message at once leave it the mentions
//! its text holds, and an edit that cannot look whether they do says that its text is written. What a
//! sentence about a message is made from is read from whichever of the four holds it. A list of messages
//! ends on the id, since a store hands them out in no order, the reads by what a message answers hold on
//! a store too large to read whole, and a read of the messages about many records finds each message,
//! though it asks in parts. That each maker makes a message by one event is tested with the makers of
//! the other records (record.rs).

mod common;
#[path = "common/highlight.rs"]
mod highlight;
#[path = "common/message.rs"]
mod message;
#[path = "common/nobodys.rs"]
mod nobodys;
#[path = "common/peers.rs"]
mod peers;
#[path = "common/two.rs"]
mod two;

use ankurah::changes::ChangeSet;
use ankurah::error::RetrievalError;
use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::proto::NodeRequestBody;
use ankurah::signals::{Peek, Subscribe};
use ankurah::types::BaseComponent;
use ankurah::{Context, EntityId, LiveQuery, View};
use ankurah_commons::messaging::Message;
use ankurah_commons::property::Timestamp;
use ankurah_commons::records::{ClosedView, Edited, EditedView};
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;
use fwd_core::durable;
use fwd_core::messages::{self, MessageParts};
use fwd_core::model::{
    FormerId, MessagePriority, MessageRouting, MessageRoutingView, MessageStatus, Placement, PlacementView,
    PrincipalKind, RelationKind, RelationStatus,
};
use fwd_core::ops::{self, CreateDecision, CreateScope, CreateTask, MessageContext};
use fwd_core::project_graph::{
    Followed, InProjectView, NodeGraph, ProjectGraph, ProjectGraphError, RecordViews, IDS_PER_READ,
};
use fwd_core::reason::MessageFacts;
use fwd_core::references;
use nobodys::nobodys;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::future::{poll_fn, Future};
use std::pin::{pin, Pin};
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::Poll;
use std::time::Duration;
use tokio::sync::mpsc;
use two::{two, two_over};

/// A message as a read takes it whole: its placement beside the views every message carries.
type Whole = (PlacementView, MessageParts);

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

    let texts = [
        (bare, "Is the retry capped?"),
        (reply, "At two seconds."),
        (edited, "Is the backoff doubled?"),
        (resolved, "Name the page."),
        (active_again, "Draw the panel."),
    ];
    let ours = BTreeSet::from(texts.map(|(id, _)| id));
    assert_eq!(ids(&t.alpha.all::<Whole>().await?), ours, "listed, and not beta's");
    let open: Vec<Whole> = t.alpha.fetch(format!("status = '{}'", MessageStatus::Active).as_str()).await?;
    assert_eq!(ids(&open), BTreeSet::from([bare, reply, edited, active_again]), "selected");
    for (id, text) in &texts {
        let (placement, (message, ..)): Whole = t.alpha.get(*id).await?;
        assert_eq!((placement.id(), message.content()?.as_str()), (*id, *text), "read by its id");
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

/// The first edit of a message gives it an `Edited`, which says when it was made and by whom, and each
/// later one sets that and adds nothing. One that says when and names no one, as an edit from before a
/// message kept its editor does once it is carried over, is printed so.
#[tokio::test]
async fn the_first_edit_of_a_message_says_when_and_by_whom_and_a_later_one_says_it_anew() -> Result<()> {
    let t = two().await?;
    let id = posted(&t.alpha, t.ines, "Is the backof doubled?", None).await?;
    let (placement, _): Whole = t.alpha.get(id).await?;
    let carried = async || -> Result<Option<(i64, Option<EntityId>)>> {
        let edited = t.alpha.component_of::<EditedView>(&placement).await?;
        Ok(edited.map(|edited| messages::last_edit(&edited)).transpose()?)
    };
    assert_eq!((carried().await?, placement.memberships().len()), (None, 4), "never edited");
    ops::edit_message(&t.alpha, t.ines, id, "Is the backoff doubled?").await?;
    let (first, by) = carried().await?.expect("edited");
    assert_eq!((by, placement.memberships().len()), (Some(t.ines), 5));
    tokio::time::sleep(Duration::from_millis(5)).await;
    ops::edit_message(&t.alpha, t.ines, id, "Is the backoff doubled each time?").await?;
    let (second, by) = carried().await?.expect("edited");
    assert_eq!((by, placement.memberships().len(), second > first), (Some(t.ines), 5, true), "edited again");

    let old = posted(&t.alpha, t.ines, "Name the page.", None).await?;
    let read: Whole = t.alpha.get(old).await?;
    let trx = t.alpha.begin();
    let edited = Edited { edited: Timestamp::from_unix_millis(7), by: None };
    trx.edit(&read.0)?.add_components(edited).await?;
    trx.commit().await?;
    let edited = t.alpha.component_of::<EditedView>(&read.0).await?;
    let printed = ops::json_of_message(&read, edited.as_ref())?;
    assert_eq!((&printed["edited"], &printed["edited_by"]), (&json!(7), &Value::Null));
    Ok(())
}

/// A look for a message's last edit, made on the message with no read, as the page makes it while it draws,
/// finds none on a message never edited alone. An edit is found with when and by whom, and one whose editor
/// does not read is an error, as a look that failed is.
#[tokio::test]
async fn a_look_that_could_not_tell_a_messages_last_edit_is_not_one_that_found_it_never_edited() -> Result<()> {
    let t = two().await?;
    let id = posted(&t.alpha, t.ines, "Is the backof doubled?", None).await?;
    let (placement, _): Whole = t.alpha.get(id).await?;
    let look = || messages::last_edit_found(placement.cast());
    assert_eq!(look()?, None, "never edited");
    ops::edit_message(&t.alpha, t.ines, id, "Is the backoff doubled?").await?;
    let edited = t.alpha.component_of::<EditedView>(&placement).await?.expect("edited");
    assert_eq!(look()?, Some((edited.edited()?.unix_millis(), Some(t.ines))));

    let trx = t.alpha.begin();
    let by = trx.edit_part::<Edited>(&placement).await?.by()?;
    by.backend.set(by.property, Some(ankurah::Value::Bool(true)));
    trx.commit().await?;
    let unread = look();
    assert!(unread.is_err(), "its editor does not read: {unread:?}");
    let failed = messages::last_edit_found(Err(RetrievalError::EntityNotFound(id)));
    assert!(failed.is_err(), "the look failed: {failed:?}");
    Ok(())
}

/// What the text of the message `id` names, a reference each, in the order the text places them, and what
/// its standing `mention` relations name, in the order of the places they record.
async fn named_and_mentioned(graph: &ProjectGraph, id: EntityId) -> Result<(Vec<EntityId>, Vec<EntityId>)> {
    let (_, (message, ..)): Whole = graph.get(id).await?;
    let named = references::stored(&ops::text(message.content())?).into_iter().map(|(_, named)| named).collect();
    let mut standing = graph.relations_from(id, Some(RelationKind::Mention)).await?;
    standing.retain(|r| r.status().ok() == Some(RelationStatus::Accepted));
    standing.sort_by_key(messages::mention_ordinal);
    Ok((named, standing.iter().map(|r| r.to_id()).collect::<Result<_, _>>()?))
}

/// What `act` came to, or nothing once it has waited `waits` times and waits again, where it is left standing.
async fn until_it_waits(act: &mut Pin<&mut impl Future<Output = Result<()>>>, waits: usize) -> Option<Result<()>> {
    let mut waited = 0;
    poll_fn(|cx| match act.as_mut().poll(cx) {
        Poll::Ready(done) => Poll::Ready(Some(done)),
        Poll::Pending if waited == waits => Poll::Ready(None),
        Poll::Pending => {
            waited += 1;
            Poll::Pending
        }
    })
    .await
}

/// An edit of a message made on the daemon's node while another stands at any one of its waits leaves the
/// message a mention for each reference of the text the two come to, and no other, whether each names a
/// thing of its own, the one that stood drops what the other keeps, or both name one thing anew.
#[tokio::test]
async fn an_edit_made_during_another_leaves_the_message_the_mentions_its_text_holds() -> Result<()> {
    let dir = tempfile::tempdir()?;
    // A store in memory has one connection, which an edit that stands may hold.
    let t = two_over(SqliteStorageEngine::open(dir.path().join("fwd.sqlite")).await?).await?;
    let filed = async |title: &str| -> Result<String> {
        let task = CreateTask { title: title.into(), ..Default::default() };
        Ok(format!("[[{}]]", ops::create_task(&t.alpha, t.ines, task).await?.to_base64()))
    };
    let (page, panel, catalog) =
        (filed("Name the page").await?, filed("Draw the panel").await?, filed("Write the catalog").await?);
    let pairs = [
        (format!("After {panel}."), format!("After {catalog}.")),
        ("After nothing.".to_string(), format!("Still after {page}.")),
        (format!("After {panel}."), format!("After {page} and {panel}.")),
    ];
    for (standing, other) in &pairs {
        for waits in 0.. {
            let id = posted(&t.alpha, t.ines, &format!("After {page}."), None).await?;
            let mut first = pin!(ops::edit_message(&t.alpha, t.ines, id, standing));
            if let Some(ended) = until_it_waits(&mut first, waits).await {
                ended?;
                assert!(waits > 0, "an edit that never waits has none made during it");
                break;
            }
            let mut second = pin!(ops::edit_message(&t.alpha, t.ines, id, other));
            // Where the first stands on what the second needs, they go on together.
            let (made, during) = match tokio::time::timeout(Duration::from_millis(100), &mut second).await {
                Ok(during) => (first.await, during),
                Err(_) => tokio::join!(first, second),
            };
            // Ankurah refuses one that read the message before the other changed it and stood on what it read.
            for refused in [made, during].into_iter().filter_map(Result::err) {
                assert_eq!(format!("{refused:#}"), "TOCTOU attempts exhausted");
            }
            let (named, mentioned) = named_and_mentioned(&t.alpha, id).await?;
            let text = said(&t.node, id).await?;
            assert_eq!(mentioned, named, "{other:?} at wait {waits} of {standing:?} came to {text:?}");
        }
    }
    Ok(())
}

/// A client's edit that takes a reference out of a message, written just after another edit that keeps it,
/// leaves the words of both, so what the message still names keeps a mention: also where the other's words
/// name it by an id it had before it was renumbered, whose mention is of the id it has now.
#[tokio::test]
async fn an_edit_that_drops_a_reference_another_keeps_at_once_leaves_it_mentioned() -> Result<()> {
    for by_a_former_id in [false, true] {
        let daemon = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
        let uuid = uuid::Uuid::new_v4();
        let hosted = ProjectGraph::ensure(daemon.context_async(DEFAULT_CONTEXT).await?, uuid, "test").await?;
        let ines = ops::ensure_principal(&hosted, "ines", "Ines", PrincipalKind::Human, None).await?;
        let task = CreateTask { title: "Name the page".into(), ..Default::default() };
        let (page, former) = (ops::create_task(&hosted, ines, task).await?, EntityId::random());
        let trx = hosted.begin();
        trx.create(&FormerId { project: hosted.project(), former: former.to_base64(), record: page }).await?;
        trx.commit().await?;
        let id = posted(&hosted, ines, &format!("After [[{}]].", page.to_base64()), None).await?;

        let there = hosted.clone();
        let writes_the_message = move |request: &NodeRequestBody| {
            matches!(request, NodeRequestBody::CommitTransaction { .. })
                && format!("{request:?}").contains(&id.to_base64())
        };
        let kept = if by_a_former_id { former } else { page };
        let keeps = format!("Still after [[{}]].", kept.to_base64());
        let keep = async move {
            if !by_a_former_id {
                return ops::edit_message(&there, ines, id, &keeps).await;
            }
            // An edit stores the id a record has now, so words that hold a former one are written by hand.
            let (placement, _): Whole = there.get(id).await?;
            let trx = there.begin();
            trx.edit_part::<Message>(&placement).await?.content()?.replace(&keeps)?;
            Ok(trx.commit().await?)
        };
        let (client, mut done) = peers::client_with_a_moment(&daemon, writes_the_message, keep).await?;
        let graph = ProjectGraph::open(client.context_async(DEFAULT_CONTEXT).await?, uuid).await?;
        ops::edit_message(&graph, ines, id, "After nothing.").await?;
        done.try_recv()??;
        assert_eq!(named_and_mentioned(&hosted, id).await?, (vec![kept], vec![page]));
    }
    Ok(())
}

/// An edit that is made and then cannot look at the message again, here since someone moved it to another
/// project in between, says that the text is written and that its mentions are what is not known.
#[tokio::test]
async fn an_edit_that_cannot_look_at_the_mentions_it_wrote_says_that_its_text_is_written() -> Result<()> {
    let daemon = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
    let (ctx, uuid) = (daemon.context_async(DEFAULT_CONTEXT).await?, uuid::Uuid::new_v4());
    let hosted = ProjectGraph::ensure(ctx.clone(), uuid, "test").await?;
    let elsewhere = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "elsewhere").await?;
    let ines = ops::ensure_principal(&hosted, "ines", "Ines", PrincipalKind::Human, None).await?;
    let id = posted(&hosted, ines, "Draw the panel.", None).await?;

    let written = AtomicBool::new(false);
    let the_look_after_the_edit = move |request: &NodeRequestBody| match request {
        NodeRequestBody::CommitTransaction { .. } => {
            written.store(true, Ordering::Relaxed);
            false
        }
        _ => written.load(Ordering::Relaxed),
    };
    let to = elsewhere.project();
    let move_it = async move {
        let message = ctx.get::<Placement>(id).await?;
        let trx = ctx.begin();
        PlacementView::name_project(&*trx.edit::<Placement>(message.entity())?, &to)?;
        Ok(trx.commit().await?)
    };
    let (client, mut moved) = peers::client_with_a_moment(&daemon, the_look_after_the_edit, move_it).await?;
    let graph = ProjectGraph::open(client.context_async(DEFAULT_CONTEXT).await?, uuid).await?;
    let failed = ops::edit_message(&graph, ines, id, "Draw the side panel.").await.expect_err("it was moved");
    moved.try_recv()??;
    assert_eq!(
        failed.to_string(),
        "the message has its new text, but whether its mentions match the text could not be checked"
    );
    let (_, (message, ..)): Whole = elsewhere.get(id).await?;
    assert_eq!(ops::text(message.content())?, "Draw the side panel.");
    Ok(())
}

/// The status of a message and what its `Closed` says, when, by whom and how, as the test below compares
/// them; no `Closed` for one that carries none.
async fn standing(graph: &ProjectGraph, id: EntityId) -> Result<(MessageStatus, Option<Ended>)> {
    let (placement, routing): (PlacementView, MessageRoutingView) = graph.get(id).await?;
    let Some(closed) = graph.component_of::<ClosedView>(&placement).await? else {
        return Ok((routing.status()?, None));
    };
    assert_eq!(closed.reason()?, None, "fwd keeps no reason of it");
    let by = closed.by()?.map(|by| by.id()).transpose()?;
    Ok((routing.status()?, Some(Ended { at: closed.closed()?.is_some(), by, outcome: closed.outcome()? })))
}

/// Whether a message's `Closed` says when it ended, who ended it, and how.
#[derive(Debug, PartialEq)]
struct Ended {
    at: bool,
    by: Option<EntityId>,
    outcome: Option<String>,
}

/// The first resolving of a message gives it a `Closed`, which says when, by whom and how it ended; made
/// active again it keeps that, with nothing in it; and resolved once more it has it filled in. After each,
/// it and the message's status say the same. A message whose status alone says that it is resolved, as one
/// carried over with no time of its resolving does, is made active by its status alone.
#[tokio::test]
async fn a_message_resolved_made_active_and_resolved_again_has_one_closed_which_says_what_its_status_does() -> Result<()>
{
    let t = two().await?;
    let id = posted(&t.alpha, t.ines, "Name the page.", None).await?;
    let resolved = |by| Some(Ended { at: true, by: Some(by), outcome: Some("resolved".into()) });
    let open_again = || Some(Ended { at: false, by: None, outcome: None });
    assert_eq!(standing(&t.alpha, id).await?, (MessageStatus::Active, None), "never resolved");
    ops::resolve_message(&t.alpha, t.ines, id).await?;
    assert_eq!(standing(&t.alpha, id).await?, (MessageStatus::Resolved, resolved(t.ines)));
    ops::unresolve_message(&t.alpha, t.ines, id).await?;
    assert_eq!(standing(&t.alpha, id).await?, (MessageStatus::Active, open_again()));
    ops::resolve_message(&t.alpha, t.omar, id).await?;
    assert_eq!(standing(&t.alpha, id).await?, (MessageStatus::Resolved, resolved(t.omar)), "by another");
    assert_eq!(t.alpha.get::<PlacementView>(id).await?.memberships().len(), 5, "its four and one `Closed`");

    let (placement, said, created, routing) = message::by_hand(t.alpha.project(), t.ines, 1, "Draw the panel.");
    let routing = MessageRouting { status: MessageStatus::Resolved, ..routing };
    let trx = t.alpha.begin();
    let carried_over = trx.create(&(placement, said, created, routing)).await?.0.id();
    trx.commit().await?;
    ops::unresolve_message(&t.alpha, t.ines, carried_over).await?;
    assert_eq!(standing(&t.alpha, carried_over).await?, (MessageStatus::Active, None), "and is given no `Closed`");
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

/// The messages about several records are found whichever part of the read asks for each: here the first of
/// two tasks is the last id of the first part, and the second the first id of the next. Each message comes
/// once, whichever project wrote it, and none about a record that was not named.
#[tokio::test]
async fn the_messages_about_records_that_two_parts_of_a_read_ask_for_are_all_found() -> Result<()> {
    let t = two().await?;
    let mut tasks = Vec::new();
    for title in ["Cap the retry delay", "Log each retry", "Name the page"] {
        let task = CreateTask { title: title.into(), ..Default::default() };
        tasks.push(ops::create_task(&t.alpha, t.ines, task).await?);
    }
    let not_named = tasks.pop().expect("the third");
    let mut about = BTreeSet::new();
    for (graph, by) in [(&t.alpha, t.ines), (&t.beta, t.omar)] {
        for task in &tasks {
            let on_it = MessageContext { task_id: Some(*task), ..Default::default() };
            about.insert(ops::post_message(graph, by, "Is it capped?", MessagePriority::Next, on_it).await?);
        }
    }
    let on_another = MessageContext { task_id: Some(not_named), ..Default::default() };
    ops::post_message(&t.alpha, t.ines, "Which page?", MessagePriority::Next, on_another).await?;

    let named: BTreeSet<EntityId> = nobodys(IDS_PER_READ - 1).chain(tasks).collect();
    let read: Vec<Whole> = t.alpha.messages_about_any("task", &named).await?;
    assert_eq!((ids(&read), read.len()), (about, 4));
    Ok(())
}

/// The answers to several questions are each given once: one of a thread that one question opens, which
/// replies to another, among them, also where the two questions fall to two reads of the store, as they do on
/// one that takes fewer values in a statement than the questions are. For no question nothing is read.
#[tokio::test]
async fn the_answers_to_several_questions_are_each_given_once_however_many_the_questions_are() -> Result<()> {
    let (store, cap) = common::store_to_cap().await?;
    let t = two_over(store).await?;
    let question = posted(&t.alpha, t.ines, "Is the retry capped?", None).await?;
    let first = posted(&t.beta, t.omar, "At two seconds.", Some(question)).await?;
    let to_both = posted(&t.alpha, t.ines, "And doubled.", Some(first)).await?;
    let another = posted(&t.alpha, t.ines, "Which page?", None).await?;
    let to_another = posted(&t.beta, t.omar, "The task's.", Some(another)).await?;
    let remark = posted(&t.alpha, t.ines, "A thread of its own.", None).await?;
    posted(&t.alpha, t.ines, "And its reply.", Some(remark)).await?;

    let questions = BTreeSet::from([question, first, another]);
    // Between the two that have an answer in common stand as many more as one read takes: ids that name no
    // record.
    let next = |n: usize| {
        let (mut bytes, at) = (question.min(first).to_bytes(), EntityId::BYTE_LEN - size_of::<u64>());
        let end = u64::from_be_bytes(bytes[at..].try_into().expect("eight bytes")) + n as u64;
        bytes[at..].copy_from_slice(&end.to_be_bytes());
        EntityId::from_bytes(bytes)
    };
    let apart = &questions | &(1..=IDS_PER_READ).map(next).collect();
    // A read names each question twice, by what replies to it and by its thread.
    let values = 2 * IDS_PER_READ as i32 + 4;
    let trx = t.alpha.begin();
    for n in 0..values {
        trx.create(&message::by_hand(t.alpha.project(), t.ines, i64::from(n), "a remark")).await?;
    }
    trx.commit().await?;
    cap.lower_to(values).await?;
    for asked in [&questions, &apart] {
        let read = t.beta.answers_to_any(asked).await?;
        assert_eq!((ids(&read), read.len()), (BTreeSet::from([first, to_both, to_another]), 3), "{}", asked.len());
    }
    assert_eq!(t.alpha.answers_to_any(&BTreeSet::new()).await?.len(), 0);
    Ok(())
}

/// The messages of a thread, and the answers to questions, read once and live, are found on a store that
/// holds more records than one statement takes values (`common`), where a read of every message fails:
/// while none of the questions has an answer, and once one has. The store holds a reply to another message
/// from the start, as a store in use does, since a read by a property that no record has would load it whole.
#[tokio::test]
async fn a_thread_and_the_answers_to_questions_are_read_on_a_store_too_large_to_read_whole() -> Result<()> {
    let (store, cap) = common::store_to_cap().await?;
    let t = two_over(store).await?;
    let question = posted(&t.alpha, t.ines, "Is the retry capped?", None).await?;
    let another = posted(&t.alpha, t.ines, "Which page?", None).await?;
    let questions = BTreeSet::from([question, another]);
    let remark = posted(&t.alpha, t.ines, "A thread of its own.", None).await?;
    posted(&t.alpha, t.ines, "And its reply.", Some(remark)).await?;
    let trx = t.alpha.begin();
    for n in 0..common::VALUES_PER_STATEMENT {
        trx.create(&message::by_hand(t.alpha.project(), t.ines, i64::from(n), "a remark")).await?;
    }
    trx.commit().await?;
    cap.lower().await?;
    let refused = t.alpha.all::<Whole>().await.map(|all| all.len()).expect_err("more than one read takes");
    assert!(refused.to_string().contains("too many SQL variables"), "{refused}");

    let live = t.alpha.query_answers_to_any(&questions)?;
    live.wait_initialized().await?;
    assert_eq!((ids(&live.peek()), live.error().value().is_none()), (BTreeSet::new(), true), "no answer, live");
    assert_eq!(t.alpha.answers_to_any(&questions).await?.len(), 0, "no answer");

    let first = posted(&t.beta, t.omar, "At two seconds.", Some(question)).await?;
    let second = posted(&t.beta, t.omar, "And doubled.", Some(first)).await?;
    let answers = BTreeSet::from([first, second]);
    assert_eq!(ids(&ops::messages_about(&t.alpha, "thread", question).await?), answers, "the thread");
    assert_eq!(ids(&ops::messages_about(&t.alpha, "reply_to", question).await?), BTreeSet::from([first]));
    assert_eq!(ids(&t.alpha.answers_to_any(&questions).await?), answers, "the answers");
    let thread = t.alpha.query_messages_about("thread", question)?;
    thread.wait_initialized().await?;
    assert_eq!((held(&thread), thread.error().value().is_none()), (answers.clone(), true), "the thread, live");
    assert_eq!(ids(&live.peek()), answers, "the answers, as the live read that stood was told of them");
    let live = t.alpha.query_answers_to_any(&questions)?;
    live.wait_initialized().await?;
    assert_eq!((ids(&live.peek()), live.error().value().is_none()), (answers, true), "the answers, live");
    Ok(())
}

/// What a sentence about a message is made from is what it was posted with, whichever component holds
/// it: whom it asks, what it is about (a task, a ruling, a scope or a highlight), the message it
/// answers and the first of its thread. A field that read as empty would be missing from the sentence
/// with nothing said.
#[tokio::test]
async fn what_a_sentence_about_a_message_is_made_from_is_what_the_message_was_posted_with() -> Result<()> {
    let t = two().await?;
    let task = CreateTask { title: "Cap the retry delay".into(), ..Default::default() };
    let task = ops::create_task(&t.alpha, t.ines, task).await?;
    let ruling = CreateDecision { title: "Two seconds at most".into(), ..Default::default() };
    let ruling = ops::create_decision(&t.alpha, t.ines, ruling).await?;
    let scope = CreateScope { title: "Replication".into(), ..Default::default() };
    let scope = ops::create_scope(&t.alpha, t.ines, scope).await?;
    let lines = highlight::whole_file(&t.alpha, t.ines).await?;
    let lea = ops::ensure_principal(&t.alpha, "lea", "Lea", PrincipalKind::Human, None).await?;

    let post = async |text: &str, mc: MessageContext| {
        ops::post_message(&t.alpha, t.ines, text, MessagePriority::Next, mc).await
    };
    let facts = async |id: EntityId| -> Result<MessageFacts> { Ok(MessageFacts::of(&t.alpha.get(id).await?)) };
    let said = |text: &str| MessageFacts { author: Some(t.ines), content: text.into(), ..Default::default() };
    let on = MessageContext::default;

    let id = post("on the task", MessageContext { task_id: Some(task), ..on() }).await?;
    assert_eq!(facts(id).await?, MessageFacts { task: Some(task), ..said("on the task") });
    let id = post("on the ruling", MessageContext { decision_id: Some(ruling), ..on() }).await?;
    assert_eq!(facts(id).await?, MessageFacts { decision: Some(ruling), ..said("on the ruling") });
    let id = post("on the scope", MessageContext { scope_id: Some(scope), ..on() }).await?;
    assert_eq!(facts(id).await?, MessageFacts { scope: Some(scope), ..said("on the scope") });
    let first = post("on the lines", MessageContext { anchor_id: Some(lines), ..on() }).await?;
    assert_eq!(facts(first).await?, MessageFacts { anchor: Some(lines), ..said("on the lines") });
    let id = post("Lea?", MessageContext { to: Some(lea.to_base64()), ..on() }).await?;
    assert_eq!(facts(id).await?, MessageFacts { to: Some(lea.to_base64()), ..said("Lea?") });
    let id = post("Anyone?", MessageContext { asks_project: true, asks_scope: Some(scope), ..on() }).await?;
    assert_eq!(facts(id).await?, MessageFacts { asks_project: true, asks_scope: Some(scope), ..said("Anyone?") });

    let second = post("an answer", MessageContext { reply_to: Some(first), ..on() }).await?;
    let third = post("an answer to it", MessageContext { reply_to: Some(second), ..on() }).await?;
    let answers = |text, reply_to| MessageFacts {
        reply_to: Some(reply_to),
        thread: Some(first),
        anchor: Some(lines),
        ..said(text)
    };
    assert_eq!(facts(second).await?, answers("an answer", first));
    assert_eq!(facts(third).await?, answers("an answer to it", second));
    Ok(())
}
