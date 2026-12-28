use super::*;
use ankurah::signals::Peek;
use ankurah::LiveQuery;
use ankurah_commons::records::{ClosedView, Edited, EditedView};
use fwd_core::project_graph::Followed;

/// The ids of the memories `query` holds now, each held through every view the read names.
fn held(query: &LiveQuery<PlacedMemory>) -> BTreeSet<EntityId> {
    query.peek().iter().map(id).collect()
}

/// One with no description, reworded and ended; one never reworded, described and ended; and one
/// still open, described and reworded: each is found by the five reads of a record of several
/// components, listed in its project, read by its id, followed from another project, held by its
/// project's live query, and held by the live read of the records another project's page names. None
/// of the reads selects by a memory's text.
#[tokio::test]
async fn a_memory_is_found_by_the_five_reads_whatever_it_leaves_out() -> Result<()> {
    let w = world().await?;
    let sam = w.sam().await?;
    let undescribed = memory(&w.widgets, &sam, RETRY).await?;
    let described = async |title: &str| {
        let new = NewMemory { title, why: RETRY_WHY, description: "thirty seconds" };
        anyhow::Ok(memories::create(&w.widgets, &sam, new).await?.memory)
    };
    let never_reworded = described("The backoff has a cap").await?;
    let open = described("The cap is read once").await?;
    for reworded in [&undescribed, &open] {
        let trx = w.widgets.begin();
        let edited = Edited { edited: Timestamp::from_unix_millis(1), by: None };
        trx.edit(&reworded.0)?.add_components(edited).await?;
        trx.commit().await?;
    }
    for ended in [&undescribed, &never_reworded] {
        end(&w.widgets, ended, "withdrawn").await?;
    }
    assert_eq!(ops::text(undescribed.1 .3.description())?, "");
    assert!(w.widgets.component_of::<EditedView>(&never_reworded.0).await?.is_none());
    assert!(w.widgets.component_of::<ClosedView>(&open.0).await?.is_none());

    let every = BTreeSet::from([&undescribed, &never_reworded, &open].map(id));
    let listed: BTreeSet<EntityId> = w.widgets.all::<PlacedMemory>().await?.iter().map(id).collect();
    assert_eq!(listed, every, "listed");
    for memory in &every {
        assert_eq!(id(&w.widgets.get::<PlacedMemory>(*memory).await?), *memory, "read by its id");
        let followed = w.relay.follow::<PlacedMemory>(*memory).await?;
        assert!(matches!(followed, Followed::Held { record, .. } if record == *memory), "followed");
    }
    let project = w.widgets.query_all::<PlacedMemory>()?;
    project.wait_initialized().await?;
    assert_eq!(held(&project), every, "held by the project's live query");
    let named = w.relay.follow_live::<PlacedMemory>(&every)?;
    named.live().wait_initialized().await?;
    assert_eq!(held(named.live()), every, "held by the live read of the records a page names");
    Ok(())
}
