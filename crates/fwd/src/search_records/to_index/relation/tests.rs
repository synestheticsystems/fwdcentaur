use super::*;
use crate::search_records::made_up::relation_of_a_word::make_relation;
use crate::search_records::made_up::two::{two, Two};
use crate::search_records::made_up::{as_it_stands, ScratchIndex};
use anyhow::{anyhow, Result};
use fwd_core::model::{MessagePriority, RelationStatus};
use fwd_core::ops::{self, CreateScope, CreateTask, MessageContext};
use fwd_search::keeping::search_index::handed_in::Handed;
use std::collections::HashSet;
use std::convert::Infallible;

/// fwd's words for its kinds of relation, as a store holds them.
const WORDS: [&str; 16] = [
    "depends_on",
    "subtask_of",
    "motivated_by",
    "discovered_from",
    "relates_to",
    "supersedes",
    "duplicates",
    "anchored_at",
    "assigned_to",
    "attached_to",
    "touched_by",
    "concerns",
    "cites",
    "worked_in",
    "step_of",
    "mention",
];

async fn task(w: &Two, title: &str) -> Result<EntityId> {
    ops::create_task(&w.alpha, w.ines, CreateTask { title: title.into(), ..Default::default() }).await
}

/// For a project none of whose mentions starts at a relation.
fn never(_: EntityId) -> Result<bool, Infallible> {
    Ok(false)
}

async fn stored(w: &Two, relation: EntityId) -> Result<StoredRelation> {
    let read = StoredRelation::read(as_it_stands(&w.alpha, relation).await?, never)?;
    read.ok_or_else(|| anyhow!("the relation is handed in"))
}

#[tokio::test]
async fn a_relation_of_each_kind_is_handed_in_with_its_word_its_ends_and_its_status() -> Result<()> {
    let w = two().await?;
    let ends = (task(&w, "Count the lanterns").await?, task(&w, "Name the lanterns").await?);
    let (from, to) = (ends.0.to_base64(), ends.1.to_base64());
    for word in WORDS {
        assert!(word.parse::<RelationKind>().is_ok(), "`{word}` is a kind of fwd's");
        let id = make_relation(&w.alpha, w.ines, Some(word), ends, RelationStatus::Accepted).await?;
        let stored = stored(&w, id).await?;
        let handed = stored.versioned();
        assert_eq!((handed.id, handed.kind, handed.status), (&*id.to_base64(), word, "accepted"));
        assert_eq!((handed.from, handed.to), (&*from, &*to), "{word}");
    }
    Ok(())
}

#[tokio::test]
async fn a_relation_of_a_kind_no_build_knows_is_handed_in_with_its_word_and_leaves_no_row() -> Result<()> {
    let w = two().await?;
    let ends = (task(&w, "Count the lanterns").await?, task(&w, "Name the lanterns").await?);
    let id = make_relation(&w.alpha, w.ines, Some("seconded_by"), ends, RelationStatus::Accepted).await?;
    let stored = stored(&w, id).await?;
    assert_eq!(stored.versioned().kind, "seconded_by");

    let mut scratch = ScratchIndex::new()?;
    assert_eq!(scratch.index.hand_in_relation(&stored.versioned())?, Handed::Unchanged);
    assert!(scratch.rows("SELECT relation FROM relation_seen")?.is_empty());
    assert!(scratch.rows("SELECT record FROM tie")?.is_empty());
    Ok(())
}

#[tokio::test]
async fn a_relation_of_no_kind_or_without_a_status_is_an_error_that_names_it() -> Result<()> {
    let w = two().await?;
    let ends = (task(&w, "Count the lanterns").await?, task(&w, "Name the lanterns").await?);
    let accepted = Some(RelationStatus::Accepted);
    for (word, status) in [(None, accepted), (Some("Seconded by"), accepted), (Some("relates_to"), None)] {
        let id = make_relation(&w.alpha, w.ines, word, ends, status).await?;
        let read = StoredRelation::read(as_it_stands(&w.alpha, id).await?, never);
        assert!(matches!(&read, Err(NotRead::Value { record, .. }) if *record == id), "{word:?} {status:?}: {read:?}");
    }
    Ok(())
}

#[tokio::test]
async fn a_worked_in_relation_that_was_retracted_takes_its_tie_away() -> Result<()> {
    let w = two().await?;
    let quay = CreateScope { title: "The quay".into(), ..Default::default() };
    let quay = ops::create_scope(&w.alpha, w.ines, quay).await?;
    let spec = CreateTask { title: "Count the lanterns".into(), scope: Some(quay), ..Default::default() };
    let task = ops::create_task(&w.alpha, w.ines, spec).await?;
    let [relation] = &w.alpha.relations_from(task, Some(RelationKind::WorkedIn)).await?[..] else {
        panic!("one relation places the task")
    };
    let ties = "SELECT record, thing, kind FROM tie";
    let mut scratch = ScratchIndex::new()?;
    scratch.index.hand_in_relation(&stored(&w, relation.id()).await?.versioned())?;
    assert_eq!(scratch.rows(ties)?, [[task.to_base64(), quay.to_base64(), "worked_in".into()]]);

    ops::unlink(&w.alpha, w.ines, RelationKind::WorkedIn, task, quay, "it is done on the pier").await?;
    let retracted = stored(&w, relation.id()).await?;
    assert_eq!(retracted.versioned().status, "retracted");
    assert_eq!(scratch.index.hand_in_relation(&retracted.versioned())?, Handed::Written);
    assert!(scratch.rows(ties)?.is_empty());
    Ok(())
}

/// Only a mention is asked about, by what it starts at, of the relations the caller holds.
#[tokio::test]
async fn a_mention_that_starts_at_a_relation_is_left_out_and_one_of_a_message_is_not() -> Result<()> {
    let w = two().await?;
    let (lanterns, lamps) = (task(&w, "Count the lanterns").await?, task(&w, "Count the lamps").await?);
    let says = format!("After [[{}]]", lanterns.to_base64());
    let on = MessageContext::default();
    let message = ops::post_message(&w.alpha, w.ines, &says, MessagePriority::Next, on).await?;
    let [of_the_message] = &w.alpha.relations_from(message, Some(RelationKind::Mention)).await?[..] else {
        panic!("one relation for the one name in the text")
    };
    let ends = (lanterns, lamps);
    let related = make_relation(&w.alpha, w.ines, Some("relates_to"), ends, RelationStatus::Accepted).await?;
    let ends = (related, lanterns);
    let of_the_relation = make_relation(&w.alpha, w.ines, Some("mention"), ends, RelationStatus::Accepted).await?;

    let relations: HashSet<EntityId> = w.alpha.all::<RelationView>().await?.iter().map(RelationView::id).collect();
    let held = |id: EntityId| Ok::<_, Infallible>(relations.contains(&id));
    assert!(StoredRelation::read(as_it_stands(&w.alpha, of_the_message.id()).await?, held)?.is_some());
    assert!(StoredRelation::read(as_it_stands(&w.alpha, of_the_relation).await?, held)?.is_none());

    let no_answer = |_: EntityId| Err::<bool, _>(anyhow!("the relations are not held"));
    assert!(StoredRelation::read(as_it_stands(&w.alpha, related).await?, no_answer)?.is_some(), "it is not asked");
    let read = StoredRelation::read(as_it_stands(&w.alpha, of_the_relation).await?, no_answer);
    assert!(matches!(&read, Err(NotRead::Failed { record, .. }) if *record == of_the_relation), "{read:?}");
    Ok(())
}
