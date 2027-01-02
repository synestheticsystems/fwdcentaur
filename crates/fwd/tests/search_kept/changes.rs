//! Each kind of change reaches the file through a listener. The store holds so many records that these few edits are
//! far from the share by which a sweep comes, which would find what no listener told of.

use crate::hosted::Hosted;
use crate::{holding, ines, retitle, task};
use anyhow::Result;
use fwd_core::intentions;
use fwd_core::model::{MessagePriority, MessageRouting, MessageStatus, PlacementView, RelationKind};
use fwd_core::ops::{self, CreateDecision, CreateScope, MessageContext};
use fwd_core::task_move::{self, Destination, MoveLock};

/// How many tasks stand beside those that change.
const OTHERS: usize = 100;

#[tokio::test]
async fn what_is_made_edited_retracted_moved_and_deleted_reaches_the_file_with_no_sweep() -> Result<()> {
    let hosted = Hosted::new()?;
    let (client, beta) = (hosted.client(&hosted.alpha).await?, hosted.client(&hosted.beta).await?);
    let graph = &client.graph;
    let ines = ines(graph).await?;
    for _ in 0..OTHERS {
        task(graph, ines, "Coil the ropes").await?;
    }
    hosted.is_current().await?;
    hosted.comes_to_hold("all of them", "SELECT count(*) || '' FROM record", &[OTHERS.to_string()]).await?;
    assert_eq!(hosted.sweeps()?, 1, "the one of the start");

    // One of each kind, by the listener on each query.
    let lanterns = task(graph, ines, "Count the lanterns").await?;
    let on_the_task = MessageContext { task_id: Some(lanterns), ..Default::default() };
    let comment = ops::post_message(graph, ines, "Seven lanterns", MessagePriority::Next, on_the_task).await?;
    let ruling = "Lanterns are counted at noon.".to_string();
    let decision = CreateDecision { title: "Counting".into(), decision: ruling, ..Default::default() };
    let decision = ops::create_decision(graph, ines, decision).await?;
    let quay = CreateScope { title: "The lanterns' quay".into(), intention: "None waits".into(), ..Default::default() };
    let quay = ops::create_scope(graph, ines, quay).await?;
    let words = "By the lanterns.".to_string();
    let boats = intentions::create(graph, ines, "Boats find the quay", words, None).await?.0.id();
    let mut made = [lanterns, comment, decision, quay, boats].map(|id| id.to_base64()).to_vec();
    made.sort();
    hosted.comes_to_hold("one of each kind", &holding("lanterns"), &made).await?;

    let via = serde_json::json!({});
    ops::link(graph, ines, RelationKind::RelatesTo, lanterns, boats, None, false, via).await?;
    let tied = format!(
        "SELECT count(*) || '' FROM tie WHERE relation IS NOT NULL AND record = '{}' AND thing = '{}'",
        lanterns.to_base64(),
        boats.to_base64()
    );
    hosted.comes_to_hold("a relation gives its tie", &tied, &["1".into()]).await?;
    ops::unlink(graph, ines, RelationKind::RelatesTo, lanterns, boats, "another quay").await?;
    hosted.comes_to_hold("a retraction takes it", &tied, &["0".into()]).await?;

    retitle(graph, lanterns, "Count the lamps").await?;
    hosted.comes_to_hold("an edit of a title alone", &holding("lamps"), &[lanterns.to_base64()]).await?;

    let placement: PlacementView = graph.get(comment).await?;
    let trx = graph.begin();
    trx.edit_part::<MessageRouting>(&placement).await?.status()?.set(&MessageStatus::Deleted)?;
    trx.commit().await?;
    let is_held = format!("SELECT count(*) || '' FROM record WHERE id = '{}'", comment.to_base64());
    hosted.comes_to_hold("a deletion", &is_held, &["0".into()]).await?;

    let lock = MoveLock::take(&hosted.paths, || panic!("no other move holds the lock")).await?;
    let to_beta = Destination::named(graph, "beta", None).await?;
    task_move::place(graph, &[lanterns], to_beta, lock).await?.make(graph, ines, None).await?;
    let project = format!("SELECT project FROM record WHERE id = '{}'", lanterns.to_base64());
    hosted.comes_to_hold("a move", &project, &[beta.graph.record().to_base64()]).await?;

    assert_eq!(hosted.sweeps()?, 1, "no sweep found any of it");
    assert_eq!(hosted.is_current().await?.words.unreadable, 0);
    drop((client, beta));
    hosted.stop().await
}
