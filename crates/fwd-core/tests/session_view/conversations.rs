//! The view asked for by a conversation's id: one no command has recorded, followed on a store too
//! large to read whole, and a recorded one, followed through a record that gives the conversation
//! to another session; and what the view says where a conversation's record cannot be read.

use super::*;
use fwd_core::session_key::{self, AppRecord, SessionsDisagree};
use fwd_core::session_view::Held;
use fwd_core::subject::Issuer;

/// Records the conversation `conversation` for the session the desktop app's id `app` names, as the
/// first command that carries the two does where the app's record of the session lists the
/// conversation alone.
pub(super) async fn record(graph: &ProjectGraph, conversation: &str, app: &str) -> Result<()> {
    let listed = |_: &str| AppRecord::Lists(vec![conversation.to_string()]);
    let found = session_key::find(graph, conversation, Some(app), listed).await?;
    found.recording.expect("the conversation to record").write(graph, &Issuer::new("claude-code")).await?;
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

/// The view asked for by a conversation's id listens to that conversation's records once one names
/// its session too, since they say which session it shows. A second record then gives the
/// conversation to another session, as two first commands at once can leave one. It changes no
/// principal and nothing else the view listens to, so it wakes the view through the conversation's
/// records alone: read again, the view is refused as a fresh read of it is, fwd not guessing which
/// session the conversation belongs to, and so are its counts (`session_view::waiting`). The view
/// asked for by the session's key shows the session still, and listens to no conversation's records.
#[tokio::test]
async fn the_view_asked_for_by_a_recorded_conversation_hears_a_record_give_it_to_another_session() -> Result<()> {
    let t = two().await?;
    let (conversation, app, other) = ("33333333-3333-4333-8333-333333333333", "local_x", "local_y");
    record(&t.alpha, conversation, app).await?;
    let subject = format!("claude-code:{app}/main");
    ops::add_principal(&t.alpha, "lead-kim", Some(AgentRole::Lead), None, None, None, Some(&subject)).await?;
    let read = async |named: &str| session_view::read(&t.alpha, named, Reader::Identity("tester")).await;
    // The session a view reads, and the names of the principals it is read from.
    let shown = |held: &Held| {
        let names: Vec<String> = held.records.holdings.iter().map(|holding| holding.handle.clone()).collect();
        (held.session.clone(), names)
    };
    let the_session_with_its_lead = (app.to_string(), vec!["lead-kim".to_string()]);
    let records = LiveRead::session_of_conversation(&t.alpha, conversation).await?;
    let alpha = t.alpha.projects().await?.into_iter().find(|p| p.name == "alpha").expect("alpha");
    let principals = LiveRead::SessionPrincipals { project: alpha, session: app.into() };

    let held = read(conversation).await?;
    assert_eq!(shown(&held), the_session_with_its_lead);
    let reads = held.live_reads();
    assert!(reads.contains(&records), "the view does not listen to its conversation's records: {reads:?}");
    assert!(reads.contains(&principals), "{reads:?}");
    let mut following = Following::open(&t.alpha, reads.clone())?;
    for read in &reads {
        following.until(read, 1).await;
    }
    // Made in beta, as a command run there makes it: the view, read through alpha, hears the
    // conversation's records of every project.
    let trx = t.beta.begin();
    let second = SessionConversation {
        project: t.beta.project(),
        conversation: conversation.into(),
        session: other.into(),
        first_carried: Some(1),
    };
    trx.create(&second).await?;
    trx.commit().await?;
    let woke = following.next().await.expect("the conversation's second record wakes the view");
    assert_eq!(woke, records);
    let refused = read(conversation).await.expect_err("two sessions claim the conversation");
    assert!(refused.is::<SessionsDisagree>(), "{refused:#}");
    let counts = session_view::waiting(&t.alpha, conversation, Reader::Identity("tester")).await;
    let refused = counts.expect_err("two sessions claim the conversation");
    assert!(refused.is::<SessionsDisagree>(), "{refused:#}");

    let by_key = read(app).await?;
    assert_eq!(shown(&by_key), the_session_with_its_lead);
    let of_a_conversation =
        |read: &LiveRead| matches!(read, LiveRead::SessionOfConversation(_) | LiveRead::AnySessionConversation);
    let reads = by_key.live_reads();
    assert!(!reads.iter().any(of_a_conversation), "asked for by its session's key, the view listens to {reads:?}");
    Ok(())
}

/// A conversation's record as a writer that left a field out stores one: by a component of the name
/// fwd's record is read by, with fewer properties.
mod sparse {
    use ankurah::{Component, Ref};
    use fwd_core::model::Project;
    use serde::{Deserialize, Serialize};

    /// A record that names no session.
    #[derive(Component, Debug, Clone, Serialize, Deserialize)]
    #[component(no_ffi)]
    pub struct SessionConversation {
        pub project: Ref<Project>,
        pub conversation: String,
    }
}

/// A read of the view that fails on a field a record lacks, as the field's getter gives the
/// failure, is said to have failed on a field that could not be read, and not on what the daemon
/// gave: here the conversation's one record names no session. The document keeps what it last
/// showed, and its line holds no id. The counts of what it holds fail as the view does.
#[tokio::test]
async fn a_view_that_reads_a_record_without_a_field_it_needs_says_that_a_field_could_not_be_read() -> Result<()> {
    let t = two().await?;
    let conversation = "33333333-3333-4333-8333-333333333333";
    let trx = t.node.begin();
    let record = sparse::SessionConversation { project: t.alpha.project(), conversation: conversation.into() };
    trx.create(&record).await?;
    trx.commit().await?;

    let shown = session_view::read(&t.alpha, "s1", Reader::Identity("tester")).await?.document(PAGE);
    let failed = session_view::read(&t.alpha, conversation, Reader::Identity("tester")).await.expect_err("no session");
    let said = shown.unreadable(&failed);
    assert_eq!(
        said.lines,
        ["fwd could not read what this session holds: a field of a record it reads could not be read. This is what it last read; it tries again."],
        "{failed:#}"
    );
    let counts = session_view::waiting(&t.alpha, conversation, Reader::Identity("tester")).await;
    let refused = counts.expect_err("no session");
    assert!(is_of_a_field(&failed) && is_of_a_field(&refused), "{failed:#}; {refused:#}");
    assert_eq!(format!("{refused:#}"), format!("{failed:#}"));
    assert_eq!(said.sections, shown.sections);
    Ok(())
}
