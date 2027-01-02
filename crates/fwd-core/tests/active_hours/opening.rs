use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

/// An hour is recorded at its first opening, by its first millisecond, and by no other opening of the same
/// hour of the clock, however late in it; the next hour is another.
#[tokio::test]
async fn the_first_opening_of_an_hour_records_it_and_a_second_adds_no_record() -> Result<()> {
    let [alpha, _] = two_over(SqliteStorageEngine::open_in_memory().await?).await?;
    let session = ISSUER.session("s1");
    for at in [TEN + 50 * 60_000, TEN + HOUR - 1, TEN] {
        active_hours::open(&alpha, &session, at).await?;
        assert_eq!(recorded(&alpha).await?, [("kite7:s1".to_string(), TEN)]);
    }
    active_hours::open(&alpha, &session, TEN + HOUR).await?;
    assert_eq!(recorded(&alpha).await?, [("kite7:s1".to_string(), TEN), ("kite7:s1".to_string(), TEN + HOUR)]);
    Ok(())
}

/// An hour recorded for one session is none of another's, one of the same key under another issuer among
/// them, and one recorded in a project is recorded in another too when an agent of the session runs a
/// command there.
#[tokio::test]
async fn an_hour_is_recorded_for_each_session_and_each_project() -> Result<()> {
    let [alpha, beta] = two_over(SqliteStorageEngine::open_in_memory().await?).await?;
    for session in [ISSUER.session("s1"), ISSUER.session("s2"), ANOTHER.session("s1")] {
        active_hours::open(&alpha, &session, TEN).await?;
    }
    active_hours::open(&beta, &ISSUER.session("s1"), TEN).await?;
    assert_eq!(recorded(&alpha).await?, ["kite7:s1", "kite7:s2", "yak3:s1"].map(|session| (session.to_string(), TEN)));
    assert_eq!(recorded(&beta).await?, [("kite7:s1".to_string(), TEN)]);
    Ok(())
}

/// Where a graph's writes have stopped, the hour is not recorded, and the opening says so.
#[tokio::test]
async fn an_hour_is_refused_where_the_graphs_writes_have_stopped() -> Result<()> {
    let [alpha, _] = two_over(SqliteStorageEngine::open_in_memory().await?).await?;
    // Another connection is up each time the gate asks, so that the first commit ends the graph's writes.
    let connections = AtomicU64::new(0);
    let gated = alpha.clone().with_write_gate(move || Some(connections.fetch_add(1, Ordering::Relaxed)), || {});
    let session = ISSUER.session("s1");
    let first = active_hours::open(&gated, &session, TEN).await;
    assert!(matches!(first, Err(ProjectGraphError::MayNotHaveReached(None))), "{first:?}");

    let next = active_hours::open(&gated, &session, TEN + HOUR).await;
    assert!(matches!(next, Err(ProjectGraphError::WritesStopped)), "{next:?}");
    assert_eq!(recorded(&alpha).await?, [("kite7:s1".to_string(), TEN)], "the hour that was refused is not recorded");
    Ok(())
}
