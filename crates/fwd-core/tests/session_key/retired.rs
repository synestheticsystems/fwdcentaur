//! Retired principals and a session's key. A retired principal moves to the key too, so that its
//! agent acts there as a build from before the key had it act in a conversation of its session,
//! and `fwd principal add`, run as it, brings it back under the key, holding lead only where its
//! session has no other lead. It holds no place against one that is not retired, and moves only
//! where no principal holds its agent's place: of an agent's retired principals the one under the
//! conversation the command carries, else the one under the latest conversation the app's record
//! lists that holds one, and of several under one conversation the one that wrote last, which is
//! the one an agent acts as where every principal bound to it is retired.

use super::*;

/// The window before the app writes a new conversation down: the agent, keyed by the conversation,
/// named itself as its principal's successor, which retired that one. A retired principal holds no
/// place, so once the app lists the conversation the successor moves to the key and the agent acts
/// as it, not as the one it retired. Its job done, the successor retires too: both principals bound
/// to the agent are retired, and it is still named, as the successor, which wrote last.
#[tokio::test]
async fn a_successor_named_before_the_app_listed_its_conversation_is_the_one_the_agent_acts_as() -> Result<()> {
    let t = two().await?;
    command(&t.alpha, C1, Some(X), lists(&[C1])).await?;
    name(&t.alpha, &under(X, MAIN), "lead-sam", AgentRole::Lead).await?;
    let (early, _) = command(&t.alpha, C2, Some(X), lists(&[C1])).await?;
    assert_eq!(early.id, C2, "not listed yet");
    // The successor is named a moment after lead-sam, so that it is the one that wrote last.
    later().await;
    let done =
        ops::add_successor(&t.alpha, "lead-sam2", None, None, None, None, Some(&under(C2, MAIN)), "lead-sam").await?;
    assert_eq!(command(&t.alpha, C2, Some(X), lists(&[C2, C1])).await?, (app_key(), Vec::new()));
    assert_eq!(acting(&t.alpha, &under(X, MAIN)).await?, Some(done.successor));
    ops::retire_principal(&t.alpha, "lead-sam2").await?;
    assert_eq!(acting(&t.alpha, &under(X, MAIN)).await?, Some(done.successor));
    Ok(())
}

/// A subagent retired its principal when its job ended, in the conversation it was named in; the
/// session met this build after a rewind. The first command moves the retired principal to the key,
/// so that the subagent, resumed in the later conversation, acts as it, retired, as a build from
/// before the key has it act in its own conversation, and `fwd principal add`, run as it, brings it
/// back there, bound under the key.
#[tokio::test]
async fn a_subagents_retired_principal_moves_to_the_key_and_comes_back_there() -> Result<()> {
    let t = two().await?;
    let done = name(&t.alpha, &under(C1, "a1"), "impl-done", AgentRole::Implementer).await?;
    ops::retire_principal(&t.alpha, "impl-done").await?;
    assert_eq!(command(&t.alpha, C2, Some(X), lists(&[C2, C1])).await?, (app_key(), Vec::new()));
    assert_eq!(bound_subject(&t.alpha, done).await?, Some(under(X, "a1")));
    assert_eq!(acting(&t.alpha, &under(X, "a1")).await?, Some(done));
    assert_eq!(add_as(&t.alpha, &under(X, "a1"), "impl-done", Some(AgentRole::Implementer)).await?, done);
    let back = t.alpha.get::<PrincipalView>(done).await?;
    assert!(back.active()?, "brought back");
    assert_eq!(back.subject()?, Some(under(X, "a1")));
    Ok(())
}

/// A retired principal holds no agent's place against one that is not retired. An agent with a
/// retired principal under the conversation the command carries and one that is not retired under
/// another listed conversation acts as the one that is not retired, which moves to the key, while
/// the retired one stays where it is, unsaid. Nor does a retired principal move where any principal,
/// retired or not, is bound to its agent under the key. A retired one with no rival moves.
#[tokio::test]
async fn a_retired_principal_never_takes_the_place_of_one_that_is_not_retired() -> Result<()> {
    let t = two().await?;
    let gone = name(&t.alpha, &under(C1, "a1"), "impl-gone", AgentRole::Implementer).await?;
    ops::retire_principal(&t.alpha, "impl-gone").await?;
    let here = name(&t.alpha, &under(C2, "a1"), "impl-here", AgentRole::Implementer).await?;
    let held = name(&t.alpha, &under(X, "a2"), "impl-held", AgentRole::Implementer).await?;
    ops::retire_principal(&t.alpha, "impl-held").await?;
    let stale = name(&t.alpha, &under(C2, "a2"), "impl-stale", AgentRole::Implementer).await?;
    ops::retire_principal(&t.alpha, "impl-stale").await?;
    let alone = name(&t.alpha, &under(C1, "a3"), "impl-alone", AgentRole::Implementer).await?;
    ops::retire_principal(&t.alpha, "impl-alone").await?;

    // The command carries C1, an earlier conversation resumed, so the retired one is reached first.
    assert_eq!(command(&t.alpha, C1, Some(X), lists(&[C2, C1])).await?, (app_key(), Vec::new()));
    assert_eq!(bound_subject(&t.alpha, here).await?, Some(under(X, "a1")));
    assert_eq!(bound_subject(&t.alpha, gone).await?, Some(under(C1, "a1")));
    assert_eq!(acting(&t.alpha, &under(X, "a1")).await?, Some(here));
    assert_eq!(bound_subject(&t.alpha, stale).await?, Some(under(C2, "a2")));
    assert_eq!(acting(&t.alpha, &under(X, "a2")).await?, Some(held));
    assert_eq!(bound_subject(&t.alpha, alone).await?, Some(under(X, "a3")));
    Ok(())
}

/// A session's own thread whose lead was succeeded after a rewind, and whose successor retired in
/// turn, has a retired principal under each of its earlier conversations and none that is not
/// retired. The one under the latest conversation the app's record lists moves to the key, and the
/// thread acts as it, as a build from before the key had it act in that conversation; the earlier
/// one stays where it is, unsaid.
#[tokio::test]
async fn an_own_thread_with_only_retired_principals_acts_as_the_one_under_its_latest_conversation() -> Result<()> {
    let t = two().await?;
    let first = name(&t.alpha, &under(C1, MAIN), "lead-one", AgentRole::Lead).await?;
    let second =
        ops::add_successor(&t.alpha, "lead-two", None, None, None, None, Some(&under(C2, MAIN)), "lead-one").await?;
    ops::retire_principal(&t.alpha, "lead-two").await?;
    assert_eq!(command(&t.alpha, C3, Some(X), lists(&[C3, C2, C1])).await?, (app_key(), Vec::new()));
    assert_eq!(bound_subject(&t.alpha, second.successor).await?, Some(under(X, MAIN)));
    assert_eq!(bound_subject(&t.alpha, first).await?, Some(under(C1, MAIN)));
    assert_eq!(acting(&t.alpha, &under(X, MAIN)).await?, Some(second.successor));
    Ok(())
}

/// A subagent with a retired principal under each of two conversations, resumed in the earlier one:
/// the principal under the conversation the command carries moves to the key, ahead of the one
/// under the later conversation, which the app's record lists first and which stays where it is.
/// The subagent acts as the one a build from before the key had it act as in the conversation it
/// runs in.
#[tokio::test]
async fn of_an_agents_retired_principals_the_one_under_the_carried_conversation_moves() -> Result<()> {
    let t = two().await?;
    let carried = name(&t.alpha, &under(C1, "a1"), "impl-carried", AgentRole::Implementer).await?;
    ops::retire_principal(&t.alpha, "impl-carried").await?;
    let other = name(&t.alpha, &under(C2, "a1"), "impl-other", AgentRole::Implementer).await?;
    ops::retire_principal(&t.alpha, "impl-other").await?;
    assert_eq!(command(&t.alpha, C1, Some(X), lists(&[C2, C1])).await?, (app_key(), Vec::new()));
    assert_eq!(bound_subject(&t.alpha, carried).await?, Some(under(X, "a1")));
    assert_eq!(bound_subject(&t.alpha, other).await?, Some(under(C2, "a1")));
    assert_eq!(acting(&t.alpha, &under(X, "a1")).await?, Some(carried));
    Ok(())
}

/// Two retired principals bound to one agent under one conversation, as two `fwd principal add`s at
/// once, both retired since, leave them: the one the agent acts as there, the one that wrote last,
/// moves to the key, though the other's name sorts first, and the other stays where it is.
#[tokio::test]
async fn of_retired_principals_bound_to_one_agent_under_one_conversation_the_one_it_acts_as_moves() -> Result<()> {
    let t = two().await?;
    let first = name(&t.alpha, &under(C1, "a1"), "impl-a", AgentRole::Implementer).await?;
    later().await;
    let last = name(&t.alpha, &under(C1, "a1"), "impl-b", AgentRole::Implementer).await?;
    ops::retire_principal(&t.alpha, "impl-a").await?;
    ops::retire_principal(&t.alpha, "impl-b").await?;
    assert_eq!(acting(&t.alpha, &under(C1, "a1")).await?, Some(last), "keyed by its conversation");
    assert_eq!(command(&t.alpha, C1, Some(X), lists(&[C1])).await?, (app_key(), Vec::new()));
    assert_eq!(bound_to(&t.alpha, &under(X, "a1")).await?, vec![last]);
    assert_eq!(bound_to(&t.alpha, &under(C1, "a1")).await?, vec![first]);
    assert_eq!(acting(&t.alpha, &under(X, "a1")).await?, Some(last));
    Ok(())
}

/// A session has one lead (D119), and a retired lead leads nothing: moved to the key beside the
/// session's lead, a retired lead gives the session no second one, and brought back it holds lead
/// again only where the session has no other, as any principal coming back does; it comes back with
/// another role.
#[tokio::test]
async fn a_retired_lead_moved_to_the_key_comes_back_as_lead_only_where_its_session_has_none() -> Result<()> {
    let t = two().await?;
    let old = name(&t.alpha, &under(C1, MAIN), "lead-old", AgentRole::Lead).await?;
    ops::retire_principal(&t.alpha, "lead-old").await?;
    name(&t.alpha, &under(C2, "a1"), "lead-sub", AgentRole::Lead).await?;
    assert_eq!(command(&t.alpha, C2, Some(X), lists(&[C2, C1])).await?, (app_key(), Vec::new()));
    assert_eq!(acting(&t.alpha, &under(X, MAIN)).await?, Some(old));
    let refused = add_as(&t.alpha, &under(X, MAIN), "lead-old", None).await.expect_err("a second lead");
    assert!(format!("{refused:#}").contains("has a lead already, @lead-sub"), "{refused:#}");
    assert_eq!(add_as(&t.alpha, &under(X, MAIN), "lead-old", Some(AgentRole::Implementer)).await?, old);
    Ok(())
}

/// A subagent's retired principal moved to the key. An older build then named the subagent anew
/// under its conversation, recorded already, and the subagent's next command moved that principal
/// beside the retired one, which holds no place against it. Its job done, the subagent retired that
/// one too: only retired principals are bound to it, and it is still named, as the one that wrote
/// last, which `fwd principal add`, run as it, brings back.
#[tokio::test]
async fn an_agent_left_with_only_retired_principals_acts_as_the_one_that_wrote_last_and_comes_back() -> Result<()> {
    let t = two().await?;
    let first = name(&t.alpha, &under(C1, "a1"), "impl-first", AgentRole::Implementer).await?;
    ops::retire_principal(&t.alpha, "impl-first").await?;
    command(&t.alpha, C1, Some(X), lists(&[C1])).await?;
    assert_eq!(bound_subject(&t.alpha, first).await?, Some(under(X, "a1")));
    // Named a moment after the first, so that it is the one that wrote last.
    later().await;
    let second = name(&t.alpha, &under(C1, "a1"), "impl-second", AgentRole::Implementer).await?;
    assert!(catch_up(&t.alpha, &under(X, "a1")).await?);
    assert_eq!(bound_subject(&t.alpha, second).await?, Some(under(X, "a1")));
    assert_eq!(acting(&t.alpha, &under(X, "a1")).await?, Some(second));
    ops::retire_principal(&t.alpha, "impl-second").await?;
    assert_eq!(acting(&t.alpha, &under(X, "a1")).await?, Some(second));
    assert_eq!(add_as(&t.alpha, &under(X, "a1"), "impl-second", None).await?, second);
    assert!(t.alpha.get::<PrincipalView>(second).await?.active()?, "brought back");
    assert_eq!(bound_subject(&t.alpha, first).await?, Some(under(X, "a1")), "the other stays bound, retired");
    Ok(())
}
