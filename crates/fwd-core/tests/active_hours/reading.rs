use super::*;

/// A session's hours are those of its agents in every project, each once, from the hour of the moment asked
/// from on; none is another session's, one of the same key under another issuer among them.
#[tokio::test]
async fn a_sessions_hours_are_read_in_every_project_from_an_hour_on() -> Result<()> {
    let [alpha, beta] = two_over(SqliteStorageEngine::open_in_memory().await?).await?;
    let session = ISSUER.session("s1");
    for (graph, hours) in [(&alpha, [0, 1, 4]), (&beta, [1, 2, 4])] {
        for hour in hours {
            active_hours::open(graph, &session, TEN + hour * HOUR).await?;
        }
    }
    active_hours::open(&alpha, &ISSUER.session("s2"), TEN + 3 * HOUR).await?;
    active_hours::open(&alpha, &ANOTHER.session("s1"), TEN + 3 * HOUR).await?;

    let from = |since: i64| active_hours::of_session(&beta, &session, since);
    assert_eq!(from(TEN).await?, [0, 1, 2, 4].map(|hour| TEN + hour * HOUR).into());
    assert_eq!(from(TEN + 2 * HOUR - 1).await?, [1, 2, 4].map(|hour| TEN + hour * HOUR).into(), "late in an hour");
    assert_eq!(from(TEN + 5 * HOUR).await?, [].into());
    Ok(())
}

/// An hour that a command opened before its conversation was recorded for the session, under the
/// conversation's id, is the session's once a command has recorded the conversation and the session has a
/// key of its own, and counts once where the same hour is recorded under the key too. An hour recorded
/// under a conversation of another session, or under the same id by another issuer, is none of its.
#[tokio::test]
async fn an_hour_recorded_under_a_conversations_id_counts_for_its_session_once_it_has_a_key() -> Result<()> {
    let [alpha, _] = two_over(SqliteStorageEngine::open_in_memory().await?).await?;
    let (session, conversation) = (ISSUER.session("app-1"), ISSUER.session("c1"));
    for at in [TEN, TEN + HOUR] {
        active_hours::open(&alpha, &conversation, at).await?;
    }
    active_hours::open(&alpha, &ISSUER.session("c2"), TEN + 3 * HOUR).await?;
    active_hours::open(&alpha, &ANOTHER.session("c1"), TEN + 4 * HOUR).await?;
    assert_eq!(active_hours::of_session(&alpha, &session, TEN).await?, [].into(), "no conversation is recorded");

    record_conversation(&alpha, "c1", &session).await?;
    for at in [TEN + HOUR, TEN + 2 * HOUR] {
        active_hours::open(&alpha, &session, at).await?;
    }
    let stored = [("app-1", 1), ("app-1", 2), ("c1", 0), ("c1", 1), ("c2", 3)]
        .map(|(key, hour)| (format!("kite7:{key}"), TEN + hour * HOUR));
    assert_eq!(recorded(&alpha).await?[..5], stored, "the records stay under the id they were made under");
    let hours = active_hours::of_session(&alpha, &session, TEN).await?;
    assert_eq!(hours, [0, 1, 2].map(|hour| TEN + hour * HOUR).into());
    Ok(())
}
