//! What a client knows of the daemon it joined: how its search stood then, whether it still answers, and whether
//! another has come in its place.

use crate::hosted::Hosted;
use anyhow::Result;
use fwd_core::daemon;
use fwd_core::search_contract::health::search_health::SearchSaid;

#[tokio::test]
async fn a_client_has_what_its_daemon_said_of_search_and_sees_when_another_has_taken_its_place() -> Result<()> {
    let hosted = Hosted::new()?;
    let client = hosted.client(&hosted.alpha).await?;
    assert!(matches!(client.search, SearchSaid::Stands(_)), "{:?}", client.search);
    assert!(matches!(daemon::search_said(&client.pf).await?, Some(SearchSaid::Stands(_))));
    assert_eq!(client.named_now()?.as_ref(), Some(&client.pf));

    hosted.kill().await?;
    assert_eq!(daemon::search_said(&client.pf).await?, None);
    assert_eq!(client.named_now()?.as_ref(), Some(&client.pf), "a daemon that was killed leaves its port file");

    // It listens on the port of the one before, which is no longer that one.
    let next = hosted.client(&hosted.alpha).await?;
    assert_eq!(next.port, client.port);
    assert_eq!(client.named_now()?.as_ref(), Some(&next.pf));
    assert_eq!(daemon::search_said(&client.pf).await?, None);
    drop((client, next));
    hosted.stop().await
}
