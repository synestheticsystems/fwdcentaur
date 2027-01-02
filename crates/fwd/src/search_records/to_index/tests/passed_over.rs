//! What the search index passes over: a memory, which is a record that is not searched, and the relations that
//! only memories have. A project that holds one, attached and touched, is read whole and handed in.

use crate::search_records::made_up::two::two;
use crate::search_records::made_up::{remembered, ScratchIndex};
use ankurah::EntityId;
use anyhow::Result;
use fwd_core::intentions;
use fwd_core::memories::{self, Occasion, Touch};
use fwd_core::model::{MessagePriority, RelationKind};
use fwd_core::ops::{self, CreateTask, MessageContext};
use fwd_core::project_graph::ProjectGraph;
use serde_json::json;
use std::collections::BTreeSet;

/// The one relation of `kind` from `from`.
async fn one_from(graph: &ProjectGraph, from: EntityId, kind: RelationKind) -> Result<EntityId> {
    match &graph.relations_from(from, Some(kind)).await?[..] {
        [relation] => Ok(relation.id()),
        several => panic!("one {kind} relation: {several:?}"),
    }
}

#[tokio::test]
async fn a_memory_with_its_attachment_its_touch_and_what_the_touch_names_leaves_no_row() -> Result<()> {
    let w = two().await?;
    let graph = &w.alpha;
    let task = CreateTask { title: "Count the lanterns".into(), ..Default::default() };
    let task = ops::create_task(graph, w.ines, task).await?;
    let words = "Whoever comes in at night sees the quay".to_string();
    let intention = intentions::create(graph, w.ines, "Boats find the quay", words, None).await?.0.id();
    ops::link(graph, w.ines, RelationKind::RelatesTo, task, intention, None, false, json!({})).await?;

    let (nora, kept) = remembered(graph).await?;
    let memory = kept.0.id();
    let bore_on = format!("the count in [[{}]]", task.to_base64());
    let occasion = Occasion { words: &bore_on, scope: None, at: fwd_core::now_ms() };
    let touches = memories::touch(graph, &nora, &[kept], occasion).await?;
    let [Touch::Written(touch)] = &touches[..] else { panic!("one touch written: {touches:?}") };
    let says = format!("As [[{}]] has it", memory.to_base64());
    let on_the_task = MessageContext { task_id: Some(task), ..Default::default() };
    let message = ops::post_message(graph, w.ines, &says, MessagePriority::Next, on_the_task).await?;

    let attached = one_from(graph, memory, RelationKind::AttachedTo).await?;
    let named_by_the_touch = one_from(graph, touch.id(), RelationKind::Mention).await?;

    let scratch = ScratchIndex::filled_from(&[graph]).await?;
    assert!(scratch.index.was_filled_whole()?);

    let [task, message, intention, memory] = [task, message, intention, memory].map(|id| id.to_base64());
    let rows = scratch.rows("SELECT id FROM record")?.concat();
    let searched = [&task, &message, &intention].map(String::clone);
    assert_eq!(BTreeSet::from_iter(rows), BTreeSet::from(searched.clone()));

    let passed_over = [attached, touch.id(), named_by_the_touch].map(|id| id.to_base64());
    let of_a_memory = |id: &String| *id == memory || passed_over.contains(id);
    // The record a tie starts at and the relation that gives it. The thing it ends at may be the memory, which
    // the message names.
    for table in [
        "SELECT record, coalesce(relation, '') FROM tie",
        "SELECT newer, older, relation FROM replacement",
        "SELECT relation FROM relation_seen",
    ] {
        let rows = scratch.rows(table)?;
        assert!(!rows.iter().flatten().any(of_a_memory), "{table}: {rows:?}");
    }

    let ties = scratch.rows("SELECT record, thing, kind FROM tie")?;
    let of_the_searched: BTreeSet<_> = ties.into_iter().filter(|tie| searched.contains(&tie[0])).collect();
    let tie = |record: &str, thing: &str, kind: &str| [record, thing, kind].map(str::to_string).to_vec();
    let wanted =
        [tie(&task, &intention, "relates_to"), tie(&message, &task, "task"), tie(&message, &memory, "mention")];
    assert_eq!(of_the_searched, BTreeSet::from(wanted));
    Ok(())
}
