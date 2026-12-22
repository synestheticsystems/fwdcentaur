//! The view asked for by a conversation's id: one no command has recorded, followed on a store too
//! large to read whole, and a recorded one, which listens to no conversation's records.

use super::*;
use fwd_core::session_key::{self, AppRecord};

/// Records the conversation `conversation` for the session the desktop app's id `app` names, as the
/// first command that carries the two does where the app's record of the session lists the
/// conversation alone.
async fn record(graph: &ProjectGraph, conversation: &str, app: &str) -> Result<()> {
    let listed = |_: &str| AppRecord::Lists(vec![conversation.to_string()]);
    let found = session_key::find(graph, conversation, Some(app), listed).await?;
    found.recording.expect("the conversation to record").write(graph).await?;
    Ok(())
}

/// The view of a conversation no command has recorded, on a store that holds more records than
/// SQLite takes values in one statement and no record of a conversation (`common`): it is read, and
/// every live read it opens calls with its first results, while the store holds no record of a
/// conversation and once it holds one. The first view listens for any record of a conversation,
/// and the first record of another conversation wakes it; read again, the view listens for the
/// conversation's own records in place of that read, and the conversation's record wakes it.
#[tokio::test]
async fn the_view_of_an_unrecorded_conversation_follows_it_on_a_store_too_large_to_read_whole() -> Result<()> {
    let (store, cap) = common::store_to_cap().await?;
    let t = two_over(store).await?;
    cap.lower().await?;
    let (unrecorded, other) = ("33333333-3333-4333-8333-333333333333", "22222222-2222-4222-8222-222222222222");
    let reads = async || {
        Ok::<_, anyhow::Error>(session_view::read(&t.alpha, unrecorded, Reader::Identity("tester")).await?.live_reads())
    };
    let first_reads = reads().await?;
    let mut first = Following::open(&t.alpha, first_reads.clone())?;
    for read in &first_reads {
        first.until(read, 1).await;
    }
    assert!(first_reads.contains(&LiveRead::AnySessionConversation), "{first_reads:?}");
    record(&t.alpha, other, "local_y").await?;
    let woke = first.next().await.expect("the first record of a conversation wakes the view");
    assert_eq!(woke, LiveRead::AnySessionConversation);

    let awaited = LiveRead::session_of_conversation(&t.alpha, unrecorded).await?;
    assert!(matches!(awaited, LiveRead::SessionOfConversation(_)), "{awaited:?}");
    let again = reads().await?;
    assert!(again.contains(&awaited) && !again.contains(&woke), "{again:?}");
    let mut second = Following::open(&t.alpha, again.clone())?;
    for read in &again {
        second.until(read, 1).await;
    }
    record(&t.alpha, unrecorded, "local_x").await?;
    second.until(&awaited, 2).await;
    Ok(())
}

/// The view asked for by the id of a conversation a record names reads the session under its key,
/// as the view asked for by that key does, and neither listens to a conversation's records: the
/// record that names the session is the one such a view waits for.
#[tokio::test]
async fn the_view_asked_for_by_a_recorded_conversation_listens_to_no_conversations_records() -> Result<()> {
    let t = two().await?;
    let (conversation, app) = ("33333333-3333-4333-8333-333333333333", "local_x");
    record(&t.alpha, conversation, app).await?;
    let of_a_conversation =
        |read: &LiveRead| matches!(read, LiveRead::SessionOfConversation(_) | LiveRead::AnySessionConversation);
    for named in [conversation, app] {
        let held = session_view::read(&t.alpha, named, Reader::Identity("tester")).await?;
        assert_eq!(held.session, app, "asked for by {named}");
        let reads = held.live_reads();
        assert!(!reads.iter().any(of_a_conversation), "asked for by {named}, it listens to {reads:?}");
    }
    Ok(())
}
