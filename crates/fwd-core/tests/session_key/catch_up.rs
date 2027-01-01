//! The catch-up: where no principal that is not retired is bound to a command's agent under the
//! key, the command moves one bound to that agent under a recorded conversation of its session, by
//! the rules of the first contact: one bound there after the conversation was recorded, or one the
//! first move left behind, once the principal that kept it out is retired. Where the one it moves
//! is not retired, the command says so. The catch-up takes the session's conversations the latest
//! first, one recorded from the app's list being dated by the first command that carries it,
//! those no command has carried by their ids, each once however many records it has, and
//! leaves alone one that two sessions claim.

use super::*;
use fwd_core::session_key::CaughtUp;

/// What the command says whose catch-up moves to `subject` what it finds for it in `graph`'s
/// project, once it has moved it.
async fn catch_up_says(graph: &ProjectGraph, subject: &str) -> Result<Vec<CaughtUp>> {
    session_key::catch_up(graph, subject, &ops::principals(graph).await?).await?.commit(graph).await
}

/// A principal the move to the key left behind is its agent's again once the one that kept it out
/// is retired, and the command that moves it says so. The thread named itself before the key, was
/// rewound, and named itself anew without succeeding the first: the first command of the later
/// conversation moved the later principal to the key and left the earlier one behind, saying that
/// the thread acts as the later. The thread retires the later one. Its next command moves the
/// earlier one to the key, and says which principal, the conversation it was bound under, and that
/// the thread acts as it now.
#[tokio::test]
async fn a_principal_left_behind_moves_once_the_one_that_kept_it_out_is_retired_and_the_command_says_so() -> Result<()>
{
    let t = two().await?;
    let old = name(&t.alpha, &under(C1, MAIN), "impl-old", AgentRole::Implementer).await?;
    let sam = name(&t.alpha, &under(C2, MAIN), "lead-sam", AgentRole::Lead).await?;
    let (_, left) = command(&t.alpha, C2, Some(X), lists(&[C2, C1])).await?;
    let said: Vec<(&str, &str)> = left.iter().map(|l| (l.principal.as_str(), l.kept_out_by.as_str())).collect();
    assert_eq!(said, vec![("impl-old", "lead-sam")]);
    assert_eq!(acting(&t.alpha, &under(X, MAIN)).await?, Some(sam));

    ops::retire_principal(&t.alpha, "lead-sam").await?;
    let moved = CaughtUp {
        project: "alpha".into(),
        principal: "impl-old".into(),
        conversation: C1.into(),
        subject: under(X, MAIN),
    };
    assert_eq!(catch_up_says(&t.alpha, &under(X, MAIN)).await?, vec![moved.clone()]);
    assert_eq!(
        moved.to_string(),
        format!("in project alpha, @impl-old was bound under the conversation {C1} of its session, and is bound to {} now, the same agent under the session's key, where no principal that is not retired was bound: the agent acts as @impl-old now", under(X, MAIN))
    );
    assert_eq!(acting(&t.alpha, &under(X, MAIN)).await?, Some(old));
    Ok(())
}

/// A principal bound under a recorded conversation's id after the conversation was recorded, by an
/// older build or in the window before the app listed it, is moved by the agent's next command that
/// finds no principal under the key, in the project it runs in; another agent's straggler is its own
/// agent's to catch up. The principals another issuer binds under the same conversation's id are no
/// stragglers of the session: with those alone bound there, the command moves nothing.
#[tokio::test]
async fn a_straggler_bound_after_its_conversation_was_recorded_is_moved_by_the_agents_next_command() -> Result<()> {
    let t = two().await?;
    command(&t.alpha, C1, Some(X), lists(&[C1])).await?;
    let theirs = of_another_issuer(&t.alpha, C1).await?;
    assert!(!catch_up(&t.alpha, &under(X, MAIN)).await? && !catch_up(&t.alpha, &under(X, "a1")).await?);
    let late = name(&t.alpha, &under(C1, MAIN), "lead-late", AgentRole::Lead).await?;
    assert!(catch_up(&t.alpha, &under(X, MAIN)).await?);
    assert_eq!(acting(&t.alpha, &under(X, MAIN)).await?, Some(late));
    assert!(!catch_up(&t.alpha, &under(X, MAIN)).await?);
    let sub = name(&t.alpha, &under(C1, "a1"), "impl-late", AgentRole::Implementer).await?;
    assert!(!catch_up(&t.alpha, &under(X, MAIN)).await?);
    assert_eq!(bound_subject(&t.alpha, sub).await?, Some(under(C1, "a1")));
    // A subagent that never named itself has no principal of its id anywhere: nothing to move.
    assert!(!catch_up(&t.alpha, &under(X, "a2")).await?);
    unmoved(&t.alpha, &theirs).await
}

/// The catch-up takes those of a session's conversations that no command has carried, which
/// nothing dates, by their ids, the greater first, in whatever order their records are read. An
/// older build bound a principal to one subagent under each of five such conversations, recorded
/// in neither order of their ids. The subagent's next command moves the principal under the
/// conversation with the greatest id, and leaves the other four behind in the order it came to
/// them, their conversations' ids descending: an answer that only one of the 120 orders five
/// records can be read in gives.
#[tokio::test]
async fn the_catch_up_takes_conversations_no_command_carried_by_their_ids() -> Result<()> {
    let t = two().await?;
    let (fourth, fifth) = ("44444444-4444-4444-8444-444444444444", "55555555-5555-4555-8555-555555555555");
    let carried = "66666666-6666-4666-8666-666666666666";
    command(&t.alpha, carried, Some(X), lists(&[carried, C3, C1, fifth, C2, fourth])).await?;
    let under_each = [(C1, "impl-1"), (C2, "impl-2"), (C3, "impl-3"), (fourth, "impl-4"), (fifth, "impl-5")];
    for (conversation, handle) in under_each {
        name(&t.alpha, &under(conversation, "a1"), handle, AgentRole::Implementer).await?;
    }
    let found = session_key::catch_up(&t.alpha, &under(X, "a1"), &ops::principals(&t.alpha).await?).await?;
    let left: Vec<&str> = found.left.iter().map(|behind| behind.principal.as_str()).collect();
    assert_eq!(left, ["impl-4", "impl-3", "impl-2", "impl-1"]);
    let moved: Vec<String> = found.commit(&t.alpha).await?.into_iter().map(|moved| moved.principal).collect();
    assert_eq!(moved, ["impl-5"]);
    Ok(())
}

/// A conversation recorded from the app's list is dated by the first command that carries it, as
/// after resuming an earlier conversation, and dated once, so that the graph knows it is the
/// session's latest: the catch-up comes to it before the conversation whose first command recorded
/// both. An older build bound a principal to one subagent under each of the two. The subagent's
/// next command moves the one under the conversation carried last, and leaves the other behind.
#[tokio::test]
async fn a_listed_conversation_a_command_carries_later_becomes_the_latest() -> Result<()> {
    let t = two().await?;
    command(&t.alpha, C2, Some(X), lists(&[C2, C1])).await?;
    later().await;
    let found = session_key::find(&t.alpha, C1, Some(X), |app| panic!("the app's record of {app} was read")).await?;
    assert_eq!(found.key, app_key());
    found.recording.expect("the date to write").write(&t.alpha, &ISSUER).await?;
    let again = session_key::find(&t.alpha, C1, Some(X), |app| panic!("the app's record of {app} was read")).await?;
    assert!(again.recording.is_none(), "dated once");
    name(&t.alpha, &under(C1, "a1"), "impl-resumed", AgentRole::Implementer).await?;
    name(&t.alpha, &under(C2, "a1"), "impl-first", AgentRole::Implementer).await?;
    let found = session_key::catch_up(&t.alpha, &under(X, "a1"), &ops::principals(&t.alpha).await?).await?;
    let left: Vec<&str> = found.left.iter().map(|behind| behind.principal.as_str()).collect();
    assert_eq!(left, ["impl-first"]);
    let moved: Vec<String> = found.commit(&t.alpha).await?.into_iter().map(|moved| moved.principal).collect();
    assert_eq!(moved, ["impl-resumed"]);
    Ok(())
}

/// A principal an older build bound under a recorded conversation's id, after the conversation was
/// recorded, and retired there is moved by its agent's next command that finds no principal under
/// the key, as one that is not retired is, and the command says nothing of it. Where a retired
/// principal is bound to the agent under the key already, the command moves nothing: the one under
/// the conversation stays, and the agent acts as the one under the key.
#[tokio::test]
async fn a_retired_straggler_is_moved_by_its_agents_next_command_where_nothing_holds_its_place() -> Result<()> {
    let t = two().await?;
    command(&t.alpha, C1, Some(X), lists(&[C1])).await?;
    let late = name(&t.alpha, &under(C1, "a1"), "impl-late", AgentRole::Implementer).await?;
    ops::retire_principal(&t.alpha, "impl-late").await?;
    assert_eq!(catch_up_says(&t.alpha, &under(X, "a1")).await?, Vec::new());
    assert_eq!(bound_subject(&t.alpha, late).await?, Some(under(X, "a1")));
    assert_eq!(acting(&t.alpha, &under(X, "a1")).await?, Some(late));
    let held = name(&t.alpha, &under(X, "a2"), "impl-held", AgentRole::Implementer).await?;
    ops::retire_principal(&t.alpha, "impl-held").await?;
    let stale = name(&t.alpha, &under(C1, "a2"), "impl-stale", AgentRole::Implementer).await?;
    ops::retire_principal(&t.alpha, "impl-stale").await?;
    assert!(!catch_up(&t.alpha, &under(X, "a2")).await?);
    assert_eq!(bound_subject(&t.alpha, stale).await?, Some(under(C1, "a2")));
    assert_eq!(acting(&t.alpha, &under(X, "a2")).await?, Some(held));
    Ok(())
}

/// The catch-up takes a conversation that has two records once, and gives once each principal
/// bound under it that it moves or leaves behind. The first command of the session's second
/// conversation recorded the first one too, from the app's list, undated, and a first command
/// that carried the first conversation at once with it recorded it as well, dated a moment later.
/// So in the catch-up's order, the latest first and the undated last, the second conversation's
/// record lies between the first one's two. An older build then bound a principal to each of two
/// subagents under the first conversation, a lead to one of them, while the session's own thread
/// leads it under the key. The first subagent's next command moves its principal to the key and
/// says so once. The other's leaves the lead behind, since a session has one lead, and gives it
/// once.
#[tokio::test]
async fn the_catch_up_takes_a_conversation_that_has_two_records_once() -> Result<()> {
    let t = two().await?;
    command(&t.alpha, C2, Some(X), lists(&[C2, C1])).await?;
    name(&t.alpha, &under(X, MAIN), "lead-sam", AgentRole::Lead).await?;
    // The other first command's record of the first conversation, dated after the second one's.
    later().await;
    let trx = t.beta.begin();
    let duplicate = SessionConversation {
        project: t.beta.project(),
        conversation: C1.into(),
        session: X.into(),
        first_carried: Some(fwd_core::now_ms()),
    };
    trx.create(&duplicate).await?;
    trx.commit().await?;
    let late = name(&t.alpha, &under(C1, "a1"), "impl-late", AgentRole::Implementer).await?;
    name(&t.alpha, &under(C1, "a2"), "lead-other", AgentRole::Lead).await?;

    let moved = CaughtUp {
        project: "alpha".into(),
        principal: "impl-late".into(),
        conversation: C1.into(),
        subject: under(X, "a1"),
    };
    assert_eq!(catch_up_says(&t.alpha, &under(X, "a1")).await?, vec![moved]);
    assert_eq!(acting(&t.alpha, &under(X, "a1")).await?, Some(late));
    let behind = LeftBehind {
        project: "alpha".into(),
        principal: "lead-other".into(),
        subject: under(C1, "a2"),
        kept_out_by: "lead-sam".into(),
        why: Why::SecondLead,
    };
    let found = session_key::catch_up(&t.alpha, &under(X, "a2"), &ops::principals(&t.alpha).await?).await?;
    assert_eq!(found.left, vec![behind]);
    Ok(())
}

/// The catch-up leaves alone a conversation that two sessions claim, as first contact does, and
/// says nothing of it. The session's first conversation has a record for the session and one
/// for another session, and an older build bound a lead to the session's own thread under it. The
/// thread's next command, in a later conversation of the session, finds no principal under the key,
/// and moves none there: the lead may be the other session's. The other session's thread does not
/// take it either. A principal then bound to the thread under the later conversation, which the
/// session alone claims, moves, and the command that moves it says nothing of the lead, which the
/// plan never comes to.
#[tokio::test]
async fn the_catch_up_leaves_alone_a_conversation_that_two_sessions_claim() -> Result<()> {
    let t = two().await?;
    command(&t.alpha, C1, Some(X), lists(&[C1])).await?;
    later().await;
    command(&t.alpha, C2, Some(X), lists(&[C2, C1])).await?;
    let trx = t.beta.begin();
    let theirs = SessionConversation {
        project: t.beta.project(),
        conversation: C1.into(),
        session: Y.into(),
        first_carried: Some(fwd_core::now_ms()),
    };
    trx.create(&theirs).await?;
    trx.commit().await?;
    let claimed = name(&t.alpha, &under(C1, MAIN), "lead-claimed", AgentRole::Lead).await?;

    for session in [X, Y] {
        let found = session_key::catch_up(&t.alpha, &under(session, MAIN), &ops::principals(&t.alpha).await?).await?;
        assert!(!found.moves() && found.left.is_empty(), "the thread of {session} moves or says lead-claimed");
        assert_eq!(acting(&t.alpha, &under(session, MAIN)).await?, None, "the thread of {session}");
    }
    assert_eq!(bound_subject(&t.alpha, claimed).await?, Some(under(C1, MAIN)));

    let late = name(&t.alpha, &under(C2, MAIN), "impl-late", AgentRole::Implementer).await?;
    let found = session_key::catch_up(&t.alpha, &under(X, MAIN), &ops::principals(&t.alpha).await?).await?;
    assert!(found.left.is_empty(), "nothing is said of lead-claimed");
    let moved: Vec<String> = found.commit(&t.alpha).await?.into_iter().map(|moved| moved.principal).collect();
    assert_eq!(moved, ["impl-late"]);
    assert_eq!(acting(&t.alpha, &under(X, MAIN)).await?, Some(late));
    assert_eq!(bound_subject(&t.alpha, claimed).await?, Some(under(C1, MAIN)));
    Ok(())
}
