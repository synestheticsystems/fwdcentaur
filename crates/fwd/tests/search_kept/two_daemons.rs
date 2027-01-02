//! Two daemons over one data folder, which two runtime folders make possible. One of them keeps search.

use crate::hosted::{until, Hosted};
use crate::{holding, in_order, ines, task};
use anyhow::Result;
use fwd_core::daemon;
use fwd_core::search_contract::health::search_health::{TableLevel, TableState};
use fwd_core::search_contract::health::words_state::{WhyNotLevel, WordsLevel};

const KEEPER: &str = "SELECT instance_id FROM keeper";

/// The second daemon's node never hears of what was written through the first, so its sweep meets less than there is.
#[tokio::test]
async fn a_second_daemon_keeps_search_once_the_first_has_ended_and_takes_nothing_out() -> Result<()> {
    let first = Hosted::new()?;
    let client = first.client(&first.alpha).await?;
    let ines = ines(&client.graph).await?;
    let before = task(&client.graph, ines, "Count the lanterns").await?;
    first.comes_to_hold("the first task", &holding("lanterns"), &in_order([before])).await?;
    first.is_current().await?;
    let keeps = first.running().await?.pf.instance_id;

    let second = first.by_another("another-run", "data");
    let beside = second.client(&second.alpha).await?;
    let search = second.stands(WordsLevel::NotOpenYet, Some(WhyNotLevel::FolderHeld)).await?;
    assert_eq!(search.vectors, TableState { level: TableLevel::NotOpenYet, reason: None });
    let meanwhile = task(&client.graph, ines, "Light the lanterns").await?;
    first.comes_to_hold("one made meanwhile", &holding("lanterns"), &in_order([before, meanwhile])).await?;
    assert_eq!(first.select(KEEPER)?, [keeps], "the second has written nothing");
    assert_eq!(second.logged("another process holds")?, 1, "nor has it come to a file");
    assert_eq!(second.search().await?.words.level, WordsLevel::NotOpenYet);

    drop(client);
    // The second has the store open still, so nothing is said of what stands beside it.
    assert!(daemon::stop(&first.paths).await?);
    let takes_over = second.running().await?.pf.instance_id;
    second.comes_to_hold("the second names itself", KEEPER, &[takes_over]).await?;
    until("the second goes over what it sees", || {
        Ok(second.logged("search went over what it can see of the store")? == 1)
    })
    .await?;
    let search = second.stands(WordsLevel::Behind, Some(WhyNotLevel::ViewInDoubt)).await?;
    assert_eq!(search.vectors.level, TableLevel::Open);
    assert_eq!(second.sweeps()?, 1, "the one of the first daemon's start");
    assert_eq!(second.select(&holding("lanterns"))?, in_order([before, meanwhile]));

    let after = task(&beside.graph, ines, "Trim the lanterns").await?;
    second.comes_to_hold("one made since", &holding("lanterns"), &in_order([before, meanwhile, after])).await?;
    drop(beside);
    second.stop().await?;

    drop(second.client(&second.alpha).await?);
    second.is_current().await?;
    assert_eq!(second.select(&holding("lanterns"))?, in_order([before, meanwhile, after]), "the next start sees all");
    second.stop().await
}
