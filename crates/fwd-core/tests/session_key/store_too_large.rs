//! A store too large to read whole: every finding answers on it, while it holds no record of a
//! conversation and once a first command has recorded one, where a read that loaded every record
//! of the store in one statement would fail.

use super::*;

/// alpha and beta over one store in memory that holds more records than SQLite takes values in one
/// statement, and no record of a conversation (`common`): `before` makes what the store holds of
/// the models fwd had before the key, then the cap is lowered. Gives what `before` gives.
async fn two_over_the_cap<T>(before: impl AsyncFnOnce(&Two) -> Result<T>) -> Result<(Two, T)> {
    let (store, cap) = common::store_to_cap().await?;
    let t = two_over(store).await?;
    let made = before(&t).await?;
    cap.lower().await?;
    Ok((t, made))
}

/// A store that holds more records than SQLite takes values in one statement, and no record of a
/// conversation, its lead bound under its conversation's id: a command in a terminal, one that
/// carries an app id whose record does not list its conversation, an address and an agent's
/// catch-up each find their session; the first command in the app records its conversation and
/// moves the lead to the key, the next finds the session by that record, and the back-out and a
/// command after it answer. A read that loaded every record of the store in one statement would
/// fail on it.
#[tokio::test]
async fn every_finding_answers_on_a_store_too_large_to_read_whole_before_and_after_its_first_record() -> Result<()> {
    let (t, lead) =
        two_over_the_cap(async |t| name(&t.alpha, &under(C1, MAIN), "lead-sam", AgentRole::Lead).await).await?;
    let own = |conversation: &str| Key { id: conversation.into(), origin: Origin::Conversation };
    assert_eq!(recorded_key(&t.alpha, C3, None).await?, own(C3));
    let not_listed = Origin::NotVouched { app_session: X.into(), why: NotVouched::NotListed, known: false };
    let nested = Key { id: NESTED.into(), origin: not_listed };
    assert_eq!(command(&t.alpha, NESTED, Some(X), lists(&[C1])).await?, (nested, Vec::new()));
    assert_eq!(session_key::named(&t.alpha, C1).await?, own(C1));
    assert!(!catch_up(&t.alpha, &under(X, MAIN)).await?, "no conversation is recorded to catch up from");

    assert_eq!(command(&t.alpha, C1, Some(X), lists(&[C1])).await?, (app_key(), Vec::new()));
    assert_eq!(bound_subject(&t.alpha, lead).await?, Some(under(X, MAIN)));
    assert_eq!(recorded_key(&t.alpha, C1, None).await?, app_key());
    assert_eq!(recorded_key(&t.alpha, C3, None).await?, own(C3));
    assert_eq!(session_key::named(&t.alpha, X).await?, app_key());

    assert_eq!(session_key::undo(&t.alpha).await?.len(), 1);
    let undone = Key { id: C1.into(), origin: Origin::Undone { app_session: Some(X.into()) } };
    assert_eq!(recorded_key(&t.alpha, C1, Some(X)).await?, undone);
    Ok(())
}
