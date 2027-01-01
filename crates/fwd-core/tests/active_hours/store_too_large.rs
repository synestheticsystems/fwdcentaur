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
