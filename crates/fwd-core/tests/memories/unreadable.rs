use super::*;
use ankurah::property::value::LWWMut;
use ankurah::{Property, Value};
use ankurah_commons::records::{Created, Description, Reason, Title};
use fwd_core::memories::{Occasion, RelationNotRead, Touch, Unreadable};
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

/// Stores in `property` a value of another type than it has, as no writer of fwd's leaves one.
fn mistype<T: Property>(property: LWWMut<T>) {
    property.backend.set(property.property, Some(Value::Bool(true)));
}

/// The ids of `unreadable`.
fn ids(unreadable: &Unreadable) -> BTreeSet<EntityId> {
    unreadable.keys().copied().collect()
}

/// The ids of the open memories attached to `actor` itself, and of what could not be read.
async fn read(w: &World, actor: &Actor) -> Result<(Vec<EntityId>, BTreeSet<EntityId>)> {
    let read = memories::attached_to_any(&w.widgets, actor.principals()).await?;
    Ok((read.listed.iter().map(|a| id(&a.memory)).collect(), ids(&read.unreadable)))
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
    assert_eq!((rows, ids(&project.unreadable)), (expected, unread));
    assert!(memories::standing(&w.widgets, &unknown).await.is_err());
    // What cannot be judged is not acted on as open.
    let before = w.written().await?;
    assert!(attach(&w.widgets, &w.tide().await?, &unknown).await.is_err());
    assert_eq!(w.written().await?, before);
    Ok(())
}

/// Two attachments without a status, of one memory, are one memory that cannot be read, by the
/// memory's id, though an attachment of it that reads stands beside them; and an attachment that does
/// not say which memory it is of is given by its own id, and says so.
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
    assert_eq!((project.listed.len(), ids(&project.unreadable)), (1, unread));
    let why = project.unreadable[&of_nothing].as_ref().expect("the relation that is why");
    let said = format!("the relation {} does not say which memory it is of", of_nothing.to_base64());
    assert_eq!(why.to_string(), said);
    Ok(())
}

/// That `refused` was refused since `relation`, one of `memory`'s, does not read, in the sentence that says so.
fn assert_not_read<T: std::fmt::Debug>(refused: Result<T>, memory: EntityId, relation: EntityId) {
    let refused = refused.expect_err("refused");
    match refused.downcast_ref::<RelationNotRead>() {
        Some(RelationNotRead::Of { memory: of, relation: named, .. }) => assert_eq!((*of, *named), (memory, relation)),
        _ => panic!("{refused:?}"),
    }
    let (memory, relation) = (memory.to_base64(), relation.to_base64());
    let said = format!("the memory {memory} cannot be read, since its relation {relation} cannot be");
    assert_eq!(refused.to_string(), said);
}

/// An attachment to impl-tide without a status, of a memory that impl-sam wrote down. Whatever asks where
/// the memory stands, or acts on it for impl-tide, is refused with the memory and the attachment, and the
/// lists it is on count it for that; impl-sam, of another session, lists it, touches it and lets it go.
#[tokio::test]
async fn an_attachment_that_cannot_be_read_stops_the_session_it_is_to_and_no_other() -> Result<()> {
    let w = world().await?;
    let (sam, tide) = (w.sam().await?, w.tide().await?);
    let it = memory(&w.widgets, &sam, RETRY).await?;
    let one = std::slice::from_ref(&it);
    let ends = (id(&it), w.tide);
    let broken = make_relation(&w.widgets, w.sam, Some("attached_to"), ends, None::<RelationStatus>).await?;
    let occasion = Occasion { words: "the reconnect", scope: None, at: 10 };

    assert_not_read(memories::standing(&w.widgets, &it).await, id(&it), broken);
    assert_not_read(attach(&w.widgets, &tide, &it).await, id(&it), broken);
    assert_not_read(memories::touch(&w.widgets, &tide, one, occasion).await, id(&it), broken);
    assert_not_read(memories::detach(&w.widgets, &tide, one, &[], "merged").await, id(&it), broken);
    let of_tide = memories::attached_to_any(&w.widgets, tide.principals()).await?;
    for mut read in [of_tide.unreadable, memories::of_project(&w.widgets).await?.unreadable] {
        let why = read.remove(&id(&it)).flatten().expect("the relation that is why");
        assert_not_read(Err::<(), _>(why.into()), id(&it), broken);
        assert!(read.is_empty());
    }

    assert_eq!(attached(&w, &sam).await?, [id(&it)]);
    let touched = memories::touch(&w.widgets, &sam, one, occasion).await?;
    assert!(matches!(touched[..], [Touch::Written(_)]), "{touched:?}");
    let detached = memories::detach(&w.widgets, &sam, one, &[], "merged").await?;
    assert_eq!(detached[0].from, [w.sam]);
    assert!(w.widgets.relation(broken).await?.closed()?.is_none(), "impl-tide's is as it was");
    Ok(())
}

/// A touch that one of the hour covers dates no attachment, so one that does not read does not stop it;
/// one of the next hour, which would date it, is refused.
#[tokio::test]
async fn a_touch_that_another_covers_asks_nothing_of_the_attachments() -> Result<()> {
    let w = world().await?;
    let sam = w.sam().await?;
    let it = memory(&w.widgets, &sam, RETRY).await?;
    let touch_at = |at| {
        memories::touch(
            &w.widgets,
            &sam,
            std::slice::from_ref(&it),
            Occasion { words: "the reconnect", scope: None, at },
        )
    };
    touch_at(10).await?;
    let ends = (id(&it), w.sam);
    let broken = make_relation(&w.widgets, w.sam, Some("attached_to"), ends, None::<RelationStatus>).await?;
    assert!(matches!(touch_at(20).await?[..], [Touch::Covered(_)]));
    assert_not_read(touch_at(3_600_000).await, id(&it), broken);
    Ok(())
}

/// Of six memories, one value that a list gives is of another type: four of their attachments, two of
/// their endings. The list of what is attached to the agent, which holds no memory that has ended, and the
/// project's each count all six among those that could not be read, and give the rest.
#[tokio::test]
async fn a_value_that_a_list_gives_and_cannot_be_read_makes_that_one_memory_unread() -> Result<()> {
    let w = world().await?;
    let (sam, tide) = (w.sam().await?, w.tide().await?);
    let kept = memory(&w.widgets, &sam, RETRY).await?;
    let mut unread = BTreeSet::new();
    for value in ["last_used", "closed", "closed_reason", "closed_by"] {
        let it = memory(&w.widgets, &tide, value).await?;
        let trx = w.widgets.begin();
        let attachment = trx.create(&accepted(&w.widgets, RelationKind::AttachedTo, id(&it), w.sam, 10)).await?;
        match value {
            "last_used" => mistype(attachment.last_used()?),
            "closed" => mistype(attachment.closed()?),
            "closed_reason" => mistype(attachment.closed_reason()?),
            _ => mistype(attachment.closed_by()?),
        }
        trx.commit().await?;
        unread.insert(id(&it));
    }
    for value in ["reason", "by"] {
        let it = memory(&w.widgets, &sam, value).await?;
        end(&w.widgets, &it, "withdrawn").await?;
        let trx = w.widgets.begin();
        let closed = trx.edit_part::<Closed>(&it.0).await?;
        match value {
            "reason" => mistype(closed.reason()?),
            _ => mistype(closed.by()?),
        }
        trx.commit().await?;
        unread.insert(id(&it));
    }

    assert_eq!(read(&w, &sam).await?, (vec![id(&kept)], unread.clone()));
    let project = memories::of_project(&w.widgets).await?;
    assert_eq!(project.listed.iter().map(|(m, _)| id(m)).collect::<Vec<_>>(), [id(&kept)]);
    assert_eq!(ids(&project.unreadable), unread);
    Ok(())
}

/// impl-sam's touch of the hour has words that are no text. Its next, of that memory and another, is
/// refused before the other is touched, since the answer would give those words; so is the read of every
/// touch of the memory. impl-tide's, which no touch of impl-sam's covers, is written.
#[tokio::test]
async fn a_touch_whose_words_cannot_be_read_stops_its_own_agent_before_anything_is_written() -> Result<()> {
    let w = world().await?;
    let (sam, tide) = (w.sam().await?, w.tide().await?);
    let it = memory(&w.widgets, &sam, RETRY).await?;
    let other = memory(&w.widgets, &sam, "The backoff has a cap").await?;
    let trx = w.widgets.begin();
    let touched = trx.create(&accepted(&w.widgets, RelationKind::TouchedBy, id(&it), w.sam, 10)).await?;
    mistype(touched.note()?);
    let broken = touched.id();
    trx.commit().await?;

    let occasion = Occasion { words: "the reconnect", scope: None, at: 20 };
    let given = [other.clone(), it.clone()];
    assert_not_read(memories::touch(&w.widgets, &sam, &given, occasion).await, id(&it), broken);
    assert!(memories::touches(&w.widgets, id(&other)).await?.is_empty(), "nothing was written");
    assert_not_read(memories::touches(&w.widgets, id(&it)).await, id(&it), broken);
    let of_tide = memories::touch(&w.widgets, &tide, &given, occasion).await?;
    assert!(matches!(of_tide[..], [Touch::Written(_), Touch::Written(_)]), "{of_tide:?}");
    Ok(())
}

/// Two made without a why and a description, and one whose placement names no project, as other writers
/// may leave them: each that is attached is among those that could not be read, the project counts the one
/// that is attached to no one too, and the rest is listed.
#[tokio::test]
async fn a_memory_that_lacks_a_part_or_its_project_fails_no_list_of_the_others() -> Result<()> {
    let w = world().await?;
    let sam = w.sam().await?;
    let kept = memory(&w.widgets, &sam, RETRY).await?;
    let (_, (.., created)) = &kept;
    let by_sam = || Created { created: Timestamp::from_unix_millis(1), by: *created.by().expect("a maker") };
    let title = |title: &str| Title { title: title.into() };
    let trx = w.widgets.begin();
    let placement = || Placement { project: w.widgets.project() };
    let partly = trx.create(&(placement(), Memory {}, title("The backoff has a cap"), by_sam())).await?.0.id();
    let attached_to_no_one = trx.create(&(placement(), Memory {}, title("It is read once"), by_sam())).await?.0.id();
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
        (project.listed.iter().map(|(m, _)| id(m)).collect::<Vec<_>>(), ids(&project.unreadable)),
        (vec![id(&kept)], BTreeSet::from([partly, nowhere, attached_to_no_one]))
    );
    Ok(())
}

/// A memory of the project that says the same, and of which it cannot be read whether it ended, one that
/// says the same and is not whole, and one that lacks its sentence may each stand in the way of a new one, which is not known: the new one is
/// written down, by an agent of another session too, and says which it was not compared with. One that says
/// something else is compared, though its end cannot be read.
#[tokio::test]
async fn a_memory_that_cannot_be_compared_stops_no_other_from_being_written_down_and_is_said() -> Result<()> {
    let w = world().await?;
    let unknown = memory(&w.widgets, &w.sam().await?, RETRY).await?;
    end(&w.widgets, &unknown, "paused").await?;
    let trx = w.widgets.begin();
    let placement = || Placement { project: w.widgets.project() };
    let partly = trx.create(&(placement(), Memory {}, Title { title: RETRY.into() })).await?.0.id();
    trx.commit().await?;
    related_at(&w.widgets, RelationKind::AttachedTo, partly, w.sam, 10).await?;
    let new = NewMemory { title: RETRY, why: RETRY_WHY, description: "" };
    let made = memories::create(&w.widgets, &w.tide().await?, new).await?;
    assert_eq!(ids(&made.not_compared), BTreeSet::from([id(&unknown), partly]));
    assert_eq!(attached_to(&w, &made.memory).await?, [w.tide]);

    let trx = w.widgets.begin();
    let untitled = trx.create(&(placement(), Memory {})).await?.0.id();
    trx.commit().await?;
    related_at(&w.widgets, RelationKind::AttachedTo, untitled, w.sam, 10).await?;
    let another = NewMemory { title: "The backoff has a cap", ..new };
    let made = memories::create(&w.widgets, &w.tide().await?, another).await?;
    assert_eq!(ids(&made.not_compared), BTreeSet::from([partly, untitled]));
    Ok(())
}

/// A memory that says the same as a new one, with an attachment whose status does not read: to an agent it
/// is not to, it is offered as any other, and the agent it is to is told of that relation, since whether the
/// memory is attached to it is not known.
#[tokio::test]
async fn a_second_sentence_is_refused_by_an_attachment_that_cannot_be_read_only_to_the_agent_it_is_to() -> Result<()> {
    let w = world().await?;
    let first = memory(&w.widgets, &w.tide().await?, RETRY).await?;
    let attached_to = RelationKind::AttachedTo.to_string();
    let relation =
        relation_of_a_word::make_relation(&w.widgets, w.sam, Some(&attached_to), (id(&first), w.sam), None).await?;

    let refused = refusal(memory(&w.widgets, &w.lead().await?, RETRY).await);
    assert!(refused.ends_with("attaches it to you"), "{refused}");
    let refused = refusal(memory(&w.widgets, &w.sam().await?, RETRY).await);
    let said = format!("the memory {} cannot be read, since its relation {relation} cannot be", id(&first));
    assert!(refused.starts_with(&said), "{refused}");
    Ok(())
}
