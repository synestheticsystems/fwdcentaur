//! The view asked for by a conversation's id: one no command has recorded, followed on a store too
//! large to read whole, and a recorded one, followed through the undoing of its record.

use super::*;
use fwd_core::session_key::{self, AppRecord};
use fwd_core::session_view::Held;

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

/// The view asked for by a conversation's id follows that conversation's records once one names its
/// session too, so that it hears the back-out undo it. The back-out puts the session's lead back
/// under the conversation and undoes the conversation's record, as two changes. The first wakes the
/// view through the session's principals: read again, it finds the session by the record still, and
/// shows it under its key, where no principal is bound any more. The second changes no principal,
/// and wakes the view through the conversation's records alone, no other change coming to it: read
/// again, the view shows the conversation keyed by its own id, with the lead.
#[tokio::test]
async fn the_view_asked_for_by_a_recorded_conversation_hears_its_record_undone() -> Result<()> {
    let t = two().await?;
    let (conversation, app) = ("33333333-3333-4333-8333-333333333333", "local_x");
    record(&t.alpha, conversation, app).await?;
    let under = |id: &str| format!("claude-code:{id}/main");
    let kim =
        ops::add_principal(&t.alpha, "lead-kim", Some(AgentRole::Lead), None, None, None, Some(&under(app))).await?;
    let read = async || session_view::read(&t.alpha, conversation, Reader::Identity("tester")).await;
    // The session a view reads, and the names of the principals it shows.
    let shown = |held: &Held| {
        let names: Vec<String> = held.document(PAGE).principals.into_iter().map(|group| group.title).collect();
        (held.session.clone(), names)
    };
    let records = LiveRead::session_of_conversation(&t.alpha, conversation).await?;
    let alpha = t.alpha.projects().await?.into_iter().find(|p| p.name == "alpha").expect("alpha");
    let principals = LiveRead::SessionPrincipals { project: alpha, session: app.into() };

    let held = read().await?;
    assert_eq!(shown(&held), (app.to_string(), vec!["lead-kim".to_string()]));
    let reads = held.live_reads();
    assert!(reads.contains(&records), "the view does not listen to its conversation's records: {reads:?}");
    assert!(reads.contains(&principals), "{reads:?}");
    let mut first = Following::open(&t.alpha, reads.clone())?;
    for read in &reads {
        first.until(read, 1).await;
    }
    let trx = t.alpha.begin();
    trx.edit(&t.alpha.get::<PrincipalView>(kim).await?)?.subject()?.set(&Some(under(conversation)))?;
    trx.commit().await?;
    first.until(&principals, 2).await;
    drop(first);

    let held = read().await?;
    assert_eq!(shown(&held), (app.to_string(), Vec::new()), "the record names the session still");
    let reads = held.live_reads();
    assert!(reads.contains(&records), "the view does not listen to its conversation's records: {reads:?}");
    let mut second = Following::open(&t.alpha, reads.clone())?;
    for read in &reads {
        second.until(read, 1).await;
    }
    for record in t.alpha.sessions_of_conversation(conversation).await? {
        let trx = t.alpha.graph_of(&record)?.begin();
        trx.edit(&record)?.undone()?.set(&Some(fwd_core::now_ms()))?;
        trx.commit().await?;
    }
    let woke = second.next().await.expect("the undoing of the conversation's record wakes the view");
    assert_eq!(woke, records);
    assert_eq!(shown(&read().await?), (conversation.to_string(), vec!["lead-kim".to_string()]));
    Ok(())
}
