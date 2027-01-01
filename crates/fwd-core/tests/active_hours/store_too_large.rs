use super::*;

/// On a store that holds more records than SQLite takes values in one statement, an hour is recorded once
/// while the store holds none, and so is the next once it holds one. A read that loaded every record of the
/// store in one statement would fail on it.
#[tokio::test]
async fn an_hour_is_opened_on_a_store_too_large_to_read_whole_before_and_after_the_first_one() -> Result<()> {
    let (store, cap) = common::store_to_cap().await?;
    let [alpha, _] = two_over(store).await?;
    cap.lower().await?;
    let session = ISSUER.session("s1");
    for at in [TEN, TEN + 1, TEN + HOUR, TEN + HOUR + 1] {
        active_hours::open(&alpha, &session, at).await?;
    }
    assert_eq!(recorded(&alpha).await?, [TEN, TEN + HOUR].map(|hour| ("kite7:s1".to_string(), hour)));
    Ok(())
}

/// On such a store a session's hours are read while it holds none, and once it holds some, whether no
/// conversation is recorded for the session or several are.
#[tokio::test]
async fn hours_are_read_on_a_store_too_large_to_read_whole_before_and_after_the_first_one() -> Result<()> {
    let (store, cap) = common::store_to_cap().await?;
    let [alpha, beta] = two_over(store).await?;
    // What records a conversation reads the principals too, of which a store in use holds some.
    ops::add_principal(&alpha, "lead-sam", Some(AgentRole::Lead), None, None, None, None).await?;
    cap.lower().await?;
    let session = ISSUER.session("app-1");
    assert_eq!(active_hours::of_session(&alpha, &session, TEN).await?, [].into());

    active_hours::open(&alpha, &session, TEN).await?;
    assert_eq!(active_hours::of_session(&alpha, &session, TEN).await?, [TEN].into());

    for (conversation, hour) in [("c1", TEN + HOUR), ("c2", TEN + 2 * HOUR)] {
        record_conversation(&beta, conversation, &session).await?;
        active_hours::open(&beta, &ISSUER.session(conversation), hour).await?;
    }
    let hours = active_hours::of_session(&alpha, &session, TEN).await?;
    assert_eq!(hours, [0, 1, 2].map(|hour| TEN + hour * HOUR).into());
    Ok(())
}
