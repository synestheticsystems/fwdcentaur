use super::*;
use crate::records::*;
use ankurah_commons::cognition::Intention;
use fwd_core::active_hours::past::{self, Counts, Recorded};
use fwd_core::model::{Placement, RelationKind, RelationView};
use fwd_core::project_graph::RECORDS_PER_READ;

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

/// What a run of the past leaves of the one session `s1`, which no principal is left out beside.
fn of_s1(written: usize, held: usize) -> Recorded {
    Recorded { sessions: [(ISSUER.session("s1"), Counts { written, held })].into(), ..Default::default() }
}

/// On such a store the past is written while it holds none of the kinds of record that show an hour, and as
/// it comes to hold one of each, before the store's first hour and after, and is said of each session before
/// the store's first conversation of one and after.
#[tokio::test]
async fn the_past_is_written_on_a_store_too_large_to_read_whole_whichever_kinds_of_record_it_holds() -> Result<()> {
    let (store, cap) = common::store_to_cap().await?;
    let [alpha, _] = two_over(store).await?;
    cap.lower().await?;
    assert_eq!(past::record(&alpha).await?, Recorded::default());

    let sam = make(&alpha, principal(&alpha, &ISSUER.agent("s1", "main")?)).await?;
    assert_eq!(past::record(&alpha).await?, Recorded::default(), "an agent that wrote nothing");

    make(&alpha, task(&alpha, sam, 0)).await?;
    assert_eq!(past::record(&alpha).await?, of_s1(1, 1));
    make(&alpha, scope(&alpha, sam, 1)).await?;
    assert_eq!(past::record(&alpha).await?, of_s1(1, 2));
    make(&alpha, anchor(&alpha, sam, 2)).await?;
    assert_eq!(past::record(&alpha).await?, of_s1(1, 3));
    make(&alpha, relation(&alpha, RelationKind::RelatesTo, sam, 3, Some((sam, 4)))).await?;
    assert_eq!(past::record(&alpha).await?, of_s1(2, 5));
    make(&alpha, decision(&alpha, sam, 5, None, Some((sam, 6)))).await?;
    assert_eq!(past::record(&alpha).await?, of_s1(2, 7));
    make(&alpha, (Placement { project: alpha.project() }, Intention {}, created(sam, 7))).await?;
    assert_eq!(past::record(&alpha).await?, of_s1(1, 8));
    commented(&alpha, sam, 8, Some(edited(Some(sam), 9)), Some(closed(sam, 10))).await?;
    assert_eq!(past::record(&alpha).await?, of_s1(3, 11));

    // The session an hour is counted for is found while the store holds no conversation of one, and then one.
    record_conversation(&alpha, "s1", &ISSUER.session("app-1")).await?;
    let of_its_key = [(ISSUER.session("app-1"), Counts { written: 0, held: 11 })].into();
    assert_eq!(past::record(&alpha).await?, Recorded { sessions: of_its_key, ..Default::default() });
    assert_eq!(recorded(&alpha).await?.len(), 11);
    Ok(())
}

/// A project that holds more records of a kind, and then more hours, than one statement takes values for, so
/// that one read of them all fails, has its past written, and written once.
#[tokio::test]
async fn the_past_is_written_in_a_project_that_holds_too_many_records_to_read_at_once() -> Result<()> {
    let (store, cap) = common::store_to_cap().await?;
    let [alpha, _] = two_over(store).await?;
    let sam = agent(&alpha, "impl-sam", &ISSUER.session("s1"), "main").await?;
    let hours = RECORDS_PER_READ + 200;
    let trx = alpha.begin();
    for hour in 0..hours as i64 {
        trx.create(&relation(&alpha, RelationKind::RelatesTo, sam, hour, None)).await?;
    }
    trx.commit().await?;
    cap.lower_to(RECORDS_PER_READ as i32 + 50).await?;
    assert!(alpha.all::<RelationView>().await.is_err(), "too many for one read");

    assert_eq!(past::record(&alpha).await?, of_s1(hours, hours));
    assert!(alpha.all::<ActiveHourView>().await.is_err(), "too many for one read");
    assert_eq!(past::record(&alpha).await?, of_s1(0, hours));
    Ok(())
}
