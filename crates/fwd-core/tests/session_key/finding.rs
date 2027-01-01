//! Finding a session's key from what a command carries and what the app's record lists. A
//! conversation no command has recorded is keyed by the app's id where a command carries that id
//! and the app's record lists the conversation, so that an agent named in one conversation acts as
//! the same principal in the next, and by its own id elsewhere, the key saying why. Once a
//! conversation is recorded, whatever names it finds its session, in every project, and the app's
//! record is not read for it again. Nothing joins a session the app's record of it does not list,
//! and a conversation that two sessions claim is refused, naming both.

use super::*;
use fwd_core::session_key::SessionsDisagree;
use fwd_core::subject::{SessionFound, SessionName};
use fwd_core::working_set::Known;

#[tokio::test]
async fn the_key_is_the_apps_id_where_its_record_lists_the_conversation_and_says_why_not_elsewhere() -> Result<()> {
    let t = two().await?;
    assert_eq!(command(&t.alpha, C1, Some(X), lists(&[C1])).await?.0, app_key());
    let not_listed = Origin::NotVouched { app_session: X.into(), why: NotVouched::NotListed, known: true };
    let nested = command(&t.alpha, NESTED, Some(X), lists(&[C1])).await?.0;
    assert_eq!(nested, Key { id: NESTED.into(), origin: not_listed });
    let unread = Origin::NotVouched { app_session: Y.into(), why: NotVouched::Unread, known: false };
    assert_eq!(command(&t.alpha, C2, Some(Y), AppRecord::Unread).await?.0, Key { id: C2.into(), origin: unread });
    let in_a_terminal = recorded_key(&t.alpha, C3, None).await?;
    assert_eq!(in_a_terminal, Key { id: C3.into(), origin: Origin::Conversation });
    assert_eq!(records(&t).await?, 1, "only the conversation the record lists is recorded");
    Ok(())
}

/// The rewind: an agent named in the first conversation acts as the same principal in the next, the
/// next is recorded once and the app's record is not read for it again, and whatever names either
/// conversation or the key finds the same session, kept across its conversations.
#[tokio::test]
async fn an_agent_named_in_one_conversation_acts_as_itself_in_the_next() -> Result<()> {
    let t = two().await?;
    command(&t.alpha, C1, Some(X), lists(&[C1])).await?;
    let lead = name(&t.alpha, &under(X, MAIN), "lead-sam", AgentRole::Lead).await?;
    assert_eq!(command(&t.alpha, C2, Some(X), lists(&[C2, C1])).await?.0, app_key());
    assert_eq!(acting(&t.alpha, &under(X, MAIN)).await?, Some(lead));
    assert_eq!(records(&t).await?, 2);
    assert_eq!(recorded_key(&t.alpha, C2, Some(X)).await?, app_key());
    assert_eq!(records(&t).await?, 2, "a conversation is recorded once");
    for named in [C1, C2, X] {
        assert_eq!(session_key::named(&t.alpha, named).await?, app_key(), "{named}");
    }
    Ok(())
}

/// The full id of [`ISSUER`]'s session whose key is `id`, as a person types it.
fn full(id: &str) -> String {
    ISSUER.session(id).to_string()
}

/// The name of a session, its key or a conversation's id, with its issuer in front or alone, finds the
/// session under its key, among the principals of every project, though another issuer's session has
/// the conversation's id for its key; and it still does once the session's one principal is retired.
#[tokio::test]
async fn a_conversations_id_with_an_issuer_or_alone_names_the_session_it_is_recorded_for() -> Result<()> {
    let t = two().await?;
    command(&t.alpha, C1, Some(X), lists(&[C1])).await?;
    name(&t.beta, &under(X, MAIN), "lead-sam", AgentRole::Lead).await?;
    of_another_issuer(&t.beta, C1).await?;
    for at_work in [true, false] {
        if !at_work {
            ops::retire_principal(&t.beta, "lead-sam").await?;
        }
        let known = Known::read(&t.alpha).await?;
        for id in [C1, X] {
            for (typed, by_key) in [(id.to_string(), X.to_string()), (full(id), full(X))] {
                let named = SessionName::parse(&typed)?.find(&t.alpha, &known).await?;
                assert_eq!(named.found, SessionFound::One(ISSUER.session(X)), "{typed}, at work: {at_work}");
                assert_eq!((named.key, named.name.to_string()), (app_key(), by_key), "{typed}");
            }
        }
    }
    Ok(())
}

/// A subagent is an identity of its own under its session (D212): named in one conversation, it
/// acts as itself in the next, and the session's own thread does not act as it.
#[tokio::test]
async fn a_subagent_named_in_one_conversation_acts_as_itself_in_the_next() -> Result<()> {
    let t = two().await?;
    command(&t.alpha, C1, Some(X), lists(&[C1])).await?;
    let sub = name(&t.alpha, &under(X, "a7b8a42"), "impl-ana", AgentRole::Implementer).await?;
    command(&t.alpha, C2, Some(X), lists(&[C2, C1])).await?;
    assert_eq!(acting(&t.alpha, &under(X, "a7b8a42")).await?, Some(sub));
    assert_eq!(acting(&t.alpha, &under(X, MAIN)).await?, None);
    Ok(())
}

/// A recorded conversation is the session's for a command that carries no app id, as an older
/// stamp does; one no command recorded keeps its own id, as an address naming it does.
#[tokio::test]
async fn a_recorded_conversation_without_the_apps_id_is_the_sessions_and_an_unknown_one_is_its_own() -> Result<()> {
    let t = two().await?;
    command(&t.alpha, C1, Some(X), lists(&[C1])).await?;
    assert_eq!(recorded_key(&t.alpha, C1, None).await?, app_key());
    let unknown = Key { id: NESTED.into(), origin: Origin::Conversation };
    assert_eq!(recorded_key(&t.alpha, NESTED, None).await?, unknown);
    assert_eq!(session_key::named(&t.alpha, NESTED).await?, unknown);
    Ok(())
}

/// A conversation recorded for one session that the app's record of another lists is refused,
/// naming both; one that record does not list keeps its own id, the recorded session's principal
/// out of reach; and a principal under a conversation the record does not list stays.
#[tokio::test]
async fn no_session_takes_another_sessions_principals() -> Result<()> {
    let t = two().await?;
    command(&t.alpha, C1, Some(X), lists(&[C1])).await?;
    let lead = name(&t.alpha, &under(X, MAIN), "lead-sam", AgentRole::Lead).await?;
    let refused = command(&t.alpha, C1, Some(Y), lists(&[C1])).await.expect_err("two sessions");
    let disagree = refused.downcast_ref::<SessionsDisagree>().expect("the typed refusal");
    assert_eq!(disagree.sessions.len(), 2);
    assert!(refused.to_string().contains(X) && refused.to_string().contains(Y), "{refused}");
    let (stranger, _) = command(&t.alpha, C1, Some(Y), lists(&[NESTED])).await?;
    let not_listed = Origin::NotVouched { app_session: Y.into(), why: NotVouched::NotListed, known: false };
    assert_eq!(stranger, Key { id: C1.into(), origin: not_listed });
    assert_eq!(acting(&t.alpha, &under(&stranger.id, MAIN)).await?, None);
    assert_eq!(acting(&t.alpha, &under(X, MAIN)).await?, Some(lead));
    let left = name(&t.alpha, &under(NESTED, "a1"), "impl-left", AgentRole::Implementer).await?;
    command(&t.alpha, C2, Some(X), lists(&[C2, C1])).await?;
    assert_eq!(bound_subject(&t.alpha, left).await?, Some(under(NESTED, "a1")));
    Ok(())
}

/// A conversation recorded in one project finds the session in every other.
#[tokio::test]
async fn a_conversation_recorded_in_one_project_finds_the_sessions_principal_in_another() -> Result<()> {
    let t = two().await?;
    command(&t.beta, C1, Some(X), lists(&[C1])).await?;
    let their_lead = name(&t.beta, &under(X, MAIN), "lead-sam", AgentRole::Lead).await?;
    command(&t.alpha, C2, Some(X), lists(&[C2, C1])).await?;
    assert_eq!(t.alpha.all::<SessionConversationView>().await?.len(), 1, "C2 was recorded in alpha");
    let hook = recorded_key(&t.beta, C2, None).await?;
    assert_eq!(acting(&t.beta, &under(&hook.id, MAIN)).await?, Some(their_lead));
    Ok(())
}

/// A conversation recorded for two sessions, as two commands recording it at once with different
/// keys could leave it, belongs to neither: fwd refuses to guess, naming both.
#[tokio::test]
async fn a_conversation_recorded_for_two_sessions_is_refused_naming_both() -> Result<()> {
    let t = two().await?;
    for (graph, session) in [(&t.alpha, X), (&t.beta, Y)] {
        let trx = graph.begin();
        let record = SessionConversation {
            project: graph.project(),
            conversation: C1.into(),
            session: session.into(),
            first_carried: Some(1),
        };
        trx.create(&record).await?;
        trx.commit().await?;
    }
    let refused = session_key::named(&t.alpha, C1).await.expect_err("refused");
    let several = refused.downcast_ref::<SessionsDisagree>().expect("the typed refusal");
    assert_eq!(several.sessions.len(), 2);
    assert!(refused.to_string().contains(&format!("{X}, for which fwd records it and {Y}")), "{refused}");
    Ok(())
}
