use super::*;
use ankurah_commons::records::{Created, Description, Reason, Title};
use relation_of_a_word::make_relation;

/// Records as a writer that left something out stores them: by components of the names fwd's are read
/// by, with fewer properties.
mod sparse {
    use ankurah::property::{Json, Ref};
    use ankurah::{Component, EntityId};
    use fwd_core::model::{Principal, Project, RelationKind, RelationStatus};
    use serde::{Deserialize, Serialize};

    /// A placement that names no project.
    #[derive(Component, Debug, Clone, Serialize, Deserialize)]
    #[component(no_ffi)]
    pub struct Placement {}

    /// A relation that does not say what it is from.
    #[derive(Component, Debug, Clone, Serialize, Deserialize)]
    #[component(no_ffi)]
    pub struct Relation {
        pub project: Ref<Project>,
        #[active_type(LWW)]
        pub kind: RelationKind,
        pub to_id: EntityId,
        #[active_type(LWW)]
        pub status: RelationStatus,
        pub created_by: Ref<Principal>,
        pub created: i64,
        pub via: Json,
    }
}

/// The ids of the open memories attached to `actor` itself, and of what could not be read.
async fn read(w: &World, actor: &Actor) -> Result<(Vec<EntityId>, BTreeSet<EntityId>)> {
    let read = memories::attached_to_any(&w.widgets, actor.principals()).await?;
    Ok((read.listed.iter().map(|a| id(&a.memory)).collect(), read.unreadable))
}

/// One ended with a word this build does not know, as a later build may write, and an attachment to a
/// record the node does not hold: each is said by its id, and neither is taken for an open memory,
/// the rest standing. One that ended with a word this build knows is on no list of what is attached.
#[tokio::test]
async fn a_memory_that_cannot_be_read_is_counted_and_never_listed_as_open() -> Result<()> {
    let w = world().await?;
    let sam = w.sam().await?;
    let kept = memory(&w.widgets, &sam, RETRY).await?;
    let unknown = memory(&w.widgets, &sam, "The backoff has a cap").await?;
    end(&w.widgets, &unknown, "paused").await?;
    let withdrawn = memory(&w.widgets, &sam, "The cap is thirty seconds").await?;
    end(&w.widgets, &withdrawn, "withdrawn").await?;
    let nothing = EntityId::from_bytes([7; 32]);
    related_at(&w.widgets, RelationKind::AttachedTo, nothing, w.sam, 10).await?;

    let unread = BTreeSet::from([id(&unknown), nothing]);
    assert_eq!(read(&w, &sam).await?, (vec![id(&kept)], unread.clone()));
    let project = memories::of_project(&w.widgets).await?;
    let ended = |s: &memories::Standing| s.ended.as_ref().map(|(outcome, _)| *outcome);
    let rows: BTreeMap<EntityId, _> = project.listed.iter().map(|(m, s)| (id(m), ended(s))).collect();
    let expected = BTreeMap::from([(id(&kept), None), (id(&withdrawn), Some(memories::Outcome::Withdrawn))]);
    assert_eq!((rows, project.unreadable), (expected, unread));
    assert!(memories::standing(&w.widgets, &unknown).await.is_err());
    // What cannot be judged is not acted on as open.
    let before = w.written().await?;
    assert!(memories::attach(&w.widgets, &w.tide().await?, &unknown).await.is_err());
    assert_eq!(w.written().await?, before);
    Ok(())
}

/// Two attachments without a status, of one memory, are one memory that cannot be read, by the
/// memory's id, though an attachment of it that reads stands beside them; and an attachment that does
/// not say which memory it is of is given by its own id.
#[tokio::test]
async fn an_attachment_that_cannot_be_read_is_said_by_its_memory_once() -> Result<()> {
    let w = world().await?;
    let sam = w.sam().await?;
    let kept = memory(&w.widgets, &sam, RETRY).await?;
    let broken = memory(&w.widgets, &sam, "The backoff has a cap").await?;
    for _ in 0..2 {
        make_relation(&w.widgets, w.sam, Some("attached_to"), (id(&broken), w.sam), None::<RelationStatus>).await?;
    }
    let trx = w.node.begin();
    let of_nothing = sparse::Relation {
        project: w.widgets.project(),
        kind: RelationKind::AttachedTo,
        to_id: w.sam,
        status: RelationStatus::Accepted,
        created_by: Ref::new(w.sam),
        created: 10,
        via: Json::new(serde_json::json!({})),
    };
    let of_nothing = trx.create(&of_nothing).await?.id();
    trx.commit().await?;

    let unread = BTreeSet::from([id(&broken), of_nothing]);
    assert_eq!(read(&w, &sam).await?, (vec![id(&kept)], unread.clone()));
    let project = memories::of_project(&w.widgets).await?;
    assert_eq!((project.listed.len(), project.unreadable), (1, unread));
    Ok(())
}

/// One made without its why and its description, and one whose placement names no project, as other
/// writers may leave them: each is among those that could not be read, and the rest is listed.
#[tokio::test]
async fn a_memory_that_lacks_a_part_or_its_project_fails_no_list_of_the_others() -> Result<()> {
    let w = world().await?;
    let sam = w.sam().await?;
    let kept = memory(&w.widgets, &sam, RETRY).await?;
    let (_, (.., created)) = &kept;
    let by_sam = || Created { created: Timestamp::from_unix_millis(1), by: *created.by().expect("a maker") };
    let title = |title: &str| Title { title: title.into() };
    let trx = w.widgets.begin();
    let placement = Placement { project: w.widgets.project() };
    let partly = trx.create(&(placement, Memory {}, title("The backoff has a cap"), by_sam())).await?.0.id();
    trx.commit().await?;
    let trx = w.node.begin();
    let (reason, description) =
        (Reason { reason: RETRY_WHY.into() }, Description { description: "thirty seconds".into() });
    let nowhere = (sparse::Placement {}, Memory {}, title("The cap is read once"), reason, description, by_sam());
    let nowhere = trx.create(&nowhere).await?.0.id();
    trx.commit().await?;
    for unread in [partly, nowhere] {
        related_at(&w.widgets, RelationKind::AttachedTo, unread, w.sam, 10).await?;
    }

    let unread = BTreeSet::from([partly, nowhere]);
    assert_eq!(read(&w, &sam).await?, (vec![id(&kept)], unread.clone()));
    let project = memories::of_project(&w.widgets).await?;
    assert_eq!(
        (project.listed.iter().map(|(m, _)| id(m)).collect::<Vec<_>>(), project.unreadable),
        (vec![id(&kept)], unread)
    );
    Ok(())
}

/// A memory of the session that cannot be read may say the same, which is not known: the new one is
/// written down, and says which it was not compared with.
#[tokio::test]
async fn a_memory_that_cannot_be_read_stops_no_other_from_being_written_down_and_is_said() -> Result<()> {
    let w = world().await?;
    let sam = w.sam().await?;
    let unknown = memory(&w.widgets, &sam, RETRY).await?;
    end(&w.widgets, &unknown, "paused").await?;
    let new = NewMemory { title: RETRY, why: RETRY_WHY, description: "" };
    let made = memories::create(&w.widgets, &w.lead().await?, new).await?;
    assert_eq!(made.not_compared, BTreeSet::from([id(&unknown)]));
    assert_eq!(held_by(&w, &made.memory).await?, [w.lead]);
    let of_another_session = NewMemory { title: "The backoff has a cap", ..new };
    let made = memories::create(&w.widgets, &w.tide().await?, of_another_session).await?;
    assert_eq!(made.not_compared, BTreeSet::new(), "attached to another session");
    Ok(())
}
