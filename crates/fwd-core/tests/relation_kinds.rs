//! A relation of a kind this build does not know, as a store in which another build wrote may hold: it
//! is named as what it is wherever a record holds its id, and no write changes it.

#[path = "common/project.rs"]
mod project;
#[path = "common/relation_of_a_word.rs"]
mod relation_of_a_word;

use ankurah::EntityId;
use anyhow::Result;
use fwd_core::model::*;
use fwd_core::ops::{self, CreateTask, Kind};
use fwd_core::reason;
use project::{project, Project};
use relation_of_a_word::make_relation;
use serde_json::json;

async fn task(p: &Project, title: &str) -> Result<EntityId> {
    ops::create_task(&p.graph, p.person, CreateTask { title: title.into(), ..Default::default() }).await
}

/// A relation between two tasks whose kind is stored as `word`, with `status`.
async fn related(p: &Project, word: Option<&str>, status: RelationStatus) -> Result<EntityId> {
    let ends = (task(p, "Cap the retry delay").await?, task(p, "Log each retry").await?);
    make_relation(&p.graph, p.person, word, ends, status).await
}

/// What names a relation by its id, for a reader or in a sentence, says that this build does not know its
/// kind, and the word.
#[tokio::test]
async fn a_relation_of_an_unknown_kind_is_named_as_one_with_its_word() -> Result<()> {
    let p = project().await?;
    let relation = related(&p, Some("seconded_by"), RelationStatus::Proposed).await?;
    let name = "a relation of a kind this build does not know, `seconded_by`";
    assert_eq!(ops::describe(&p.graph, relation).await?, Some((Kind::Relation, name.into())));
    let expected = json!({"id": relation.to_base64(), "kind": "relation", "name": name});
    assert_eq!(ops::reference_json(&p.graph, relation).await?, expected);
    Ok(())
}

/// The sentence of a notification that a relation was proposed, as an inbox gives it, says so of a
/// relation of a kind this build does not know, naming its two ends.
#[tokio::test]
async fn a_notification_of_a_proposed_relation_of_an_unknown_kind_says_its_word_and_its_ends() -> Result<()> {
    let p = project().await?;
    let relation = related(&p, Some("seconded_by"), RelationStatus::Proposed).await?;
    let target = json!({"type": "Relation", "id": relation.to_base64()});
    let originator = json!({"actor_id": p.person.to_base64(), "relation_id": relation.to_base64()});
    let (kind, priority) = (NotificationType::TaskProposed, MessagePriority::Next);
    let told = ops::create_notification(&p.graph, p.agent, kind, priority, target, originator).await?;
    let sentence = reason::plain(&reason::gather(&p.graph, &p.graph.get(told).await?, None).await?);
    assert_eq!(
        sentence,
        "tester proposed a relation of a kind this build does not know, `seconded_by`, from Cap the retry delay to Log each retry"
    );
    Ok(())
}

/// A relation whose kind is missing, or is no well-formed word, is not named: what names it fails.
#[tokio::test]
async fn a_relation_of_no_kind_is_not_named() -> Result<()> {
    let p = project().await?;
    for word in [None, Some("Seconded by")] {
        let relation = related(&p, word, RelationStatus::Accepted).await?;
        assert!(ops::describe(&p.graph, relation).await.is_err(), "{word:?}");
    }
    Ok(())
}

/// What the store holds of `relation` that a write could change.
async fn stored(p: &Project, relation: EntityId) -> Result<serde_json::Value> {
    let r = p.graph.relation(relation).await?;
    Ok(json!([ops::json_of_relation(&r)?, serde_json::Value::from(r.via()?)]))
}

/// Fails unless `refused` is the refusal to change `relation`, naming it and the word of its kind.
fn assert_refused<T: std::fmt::Debug>(refused: Result<T>, relation: EntityId, word: &str) {
    let refused = refused.unwrap_err();
    match refused.downcast_ref::<ChangeRefused>() {
        Some(ChangeRefused::UnknownKind { relation: named, word: its }) => {
            assert_eq!((*named, its.as_str()), (relation, word));
        }
        _ => panic!("{refused:?}"),
    }
    let said = refused.to_string();
    assert!(said.contains(&relation.to_string()) && said.contains(word), "{said}");
}

/// A proposed relation of a kind this build does not know is neither approved nor rejected, and one that
/// was accepted is refused for its kind too.
#[tokio::test]
async fn a_relation_of_an_unknown_kind_is_neither_approved_nor_rejected() -> Result<()> {
    let p = project().await?;
    for status in [RelationStatus::Proposed, RelationStatus::Accepted] {
        let relation = related(&p, Some("seconded_by"), status).await?;
        let before = stored(&p, relation).await?;
        for approve in [true, false] {
            let decided = ops::decide_relation(&p.graph, p.person, relation, approve, Some("not now")).await;
            assert_refused(decided, relation, "seconded_by");
        }
        assert_eq!(stored(&p, relation).await?, before);
    }
    Ok(())
}

/// Naming a relation of a kind this build does not know as a step checks, unchecks and takes off nothing.
#[tokio::test]
async fn a_relation_of_an_unknown_kind_is_changed_by_no_write_of_a_step() -> Result<()> {
    let p = project().await?;
    let relation = related(&p, Some("seconded_by"), RelationStatus::Accepted).await?;
    let task = p.graph.relation(relation).await?.to_id()?;
    let before = stored(&p, relation).await?;
    for check in [true, false] {
        assert_refused(ops::check_step(&p.graph, p.person, relation, check).await, relation, "seconded_by");
        assert_eq!(stored(&p, relation).await?, before);
    }
    let removed = ops::remove_step(&p.graph, p.person, task, relation, "added by mistake", false).await;
    assert_refused(removed, relation, "seconded_by");
    assert_eq!(stored(&p, relation).await?, before);
    Ok(())
}

/// A proposed relation whose kind is missing is broken: it is neither approved nor rejected, and the
/// refusal names it.
#[tokio::test]
async fn a_relation_with_no_kind_is_neither_approved_nor_rejected() -> Result<()> {
    let p = project().await?;
    let relation = related(&p, None, RelationStatus::Proposed).await?;
    for approve in [true, false] {
        let refused = ops::decide_relation(&p.graph, p.person, relation, approve, None).await.unwrap_err();
        let Some(ChangeRefused::KindNotRead { relation: named, .. }) = refused.downcast_ref() else {
            panic!("{refused:?}")
        };
        assert_eq!(*named, relation);
        assert!(refused.to_string().contains(&relation.to_string()), "{refused}");
    }
    assert_eq!(p.graph.relation(relation).await?.status()?, RelationStatus::Proposed);
    Ok(())
}
