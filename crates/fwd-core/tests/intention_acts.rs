//! What is done to an intention that whoever works by it must hear of (`fwd_core::intentions`'s
//! acts), on one store in memory holding two projects, alpha and beta: a response is a comment on
//! the intention, made where it is placed, that names what the project it is written from names;
//! each change is written with a comment that says what it was, the note its writer adds after it;
//! a refused act writes neither, one that finds the intention ended meanwhile among them; and
//! routing tells the intention's holders, those an act took it off and whoever's words it is in,
//! never its writer.

#[path = "common/message.rs"]
mod message;
#[path = "common/peers.rs"]
mod peers;

use ankurah::property::Json;
use ankurah::{policy::DEFAULT_CONTEXT, EntityId};
use ankurah_commons::records::{ClosedView, EditedView};
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;
use fwd_core::durable;
use fwd_core::intentions::{self, IntentionParts};
use fwd_core::messages::MessageParts;
use fwd_core::model::*;
use fwd_core::ops::{self, MessageContext};
use fwd_core::project_graph::{InProjectView, ProjectGraph};
use fwd_core::routing;
use peers::SqliteNode;
use serde_json::{json, Value};
use std::cell::RefCell;

/// alpha's people, Ines and Omar, and its agent impl-tide; beta's agent impl-reef. Ines said what
/// impl-tide wrote down as the intention `it`, in alpha, which is assigned to impl-tide and
/// impl-reef. `seen` holds the comments on it a test has read ([`latest`]).
struct World {
    daemon: SqliteNode,
    /// alpha's, by which a client opens it.
    uuid: uuid::Uuid,
    alpha: ProjectGraph,
    beta: ProjectGraph,
    ines: EntityId,
    omar: EntityId,
    tide: EntityId,
    reef: EntityId,
    it: (PlacementView, IntentionParts),
    seen: RefCell<Vec<EntityId>>,
}

async fn world() -> Result<World> {
    let daemon = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
    let ctx = daemon.context_async(DEFAULT_CONTEXT).await?;
    let uuid = uuid::Uuid::new_v4();
    let alpha = ProjectGraph::ensure(ctx.clone(), uuid, "alpha").await?;
    let beta = ProjectGraph::ensure(ctx, uuid::Uuid::new_v4(), "beta").await?;
    let person = |graph, handle: &'static str| ops::ensure_principal(graph, handle, handle, PrincipalKind::Human, None);
    let agent = |graph, handle: &'static str| ops::ensure_principal(graph, handle, handle, PrincipalKind::Agent, None);
    let (ines, omar) = (person(&alpha, "ines").await?, person(&alpha, "omar").await?);
    let (tide, reef) = (agent(&alpha, "impl-tide").await?, agent(&beta, "impl-reef").await?);
    let words = "The list stays where I left it.".to_string();
    let it = intentions::create(&alpha, tide, "Readers keep their place", words, Some(ines)).await?;
    intentions::assign(&alpha, tide, &it, tide).await?;
    intentions::assign(&beta, reef, &it, reef).await?;
    Ok(World { daemon, uuid, alpha, beta, ines, omar, tide, reef, it, seen: RefCell::new(Vec::new()) })
}

/// The comments on the intention `intention`, in alpha, where it is placed: the messages its
/// `concerns` relations join to it.
async fn comments_on(w: &World, intention: EntityId) -> Result<Vec<(PlacementView, MessageParts)>> {
    let mut on = Vec::new();
    for m in w.alpha.all::<(PlacementView, MessageParts)>().await? {
        let joined = w.alpha.relations_from(m.0.id(), Some(RelationKind::Concerns)).await?;
        if joined.iter().any(|r| r.to_id().ok() == Some(intention)) {
            on.push(m);
        }
    }
    Ok(on)
}

/// The comments on the intention `it`.
async fn comments(w: &World) -> Result<Vec<(PlacementView, MessageParts)>> {
    comments_on(w, w.it.0.id()).await
}

/// The one comment on `it` written since the test last read one: each act writes one, and two
/// written in the same millisecond are told apart by which was read before.
async fn latest(w: &World) -> Result<(PlacementView, MessageParts)> {
    let on = comments(w).await?;
    let mut seen = w.seen.borrow_mut();
    let mut new: Vec<(PlacementView, MessageParts)> = on.into_iter().filter(|(m, _)| !seen.contains(&m.id())).collect();
    assert_eq!(new.len(), 1, "one comment since the last read");
    let comment = new.remove(0);
    seen.push(comment.0.id());
    Ok(comment)
}

/// What `comment` says, and who wrote it.
fn said((_, (message, written, _)): &(PlacementView, MessageParts)) -> Result<(String, EntityId)> {
    Ok((ops::text(message.content())?, written.by()?.id()?))
}

/// Whom routing tells of `comment`, and why, sorted.
async fn told(w: &World, comment: &(PlacementView, MessageParts)) -> Result<Vec<(EntityId, String)>> {
    let planned = routing::plan_for_message(&w.alpha, comment).await?;
    let mut told: Vec<(EntityId, String)> = planned
        .iter()
        .inspect(|p| assert_eq!(p.notification_type, NotificationType::IntentionCommented))
        .map(|p| (p.recipient, p.originator["why"].as_str().unwrap_or_default().to_string()))
        .collect();
    told.sort();
    Ok(told)
}

fn sorted(mut told: Vec<(EntityId, &str)>) -> Vec<(EntityId, String)> {
    told.sort();
    told.into_iter().map(|(p, why)| (p, why.to_string())).collect()
}

/// The principal `id` as a message's text stores a reference to it, which every reader names.
fn stored(id: EntityId) -> String {
    format!("[[{}]]", id.to_base64())
}

/// The error `result` failed with, as text.
fn refusal<T: std::fmt::Debug>(result: Result<T>) -> String {
    format!("{:#}", result.expect_err("refused"))
}

/// A response is a comment on the intention in the words it was given, made in the intention's
/// project whichever project's graph it is given, which reaches the intention's holders, in
/// whichever project each is, and not Ines, its speaker, who wrote it.
#[tokio::test]
async fn a_response_is_a_comment_on_the_intention_where_it_is_placed_that_its_holders_hear_of() -> Result<()> {
    let w = world().await?;
    let text = "Only on the list page.\n\nNot the search page.\n";
    let made = intentions::respond(&w.beta, w.ines, &w.it, text).await?;
    let response = latest(&w).await?;
    let (placement, (message, written, _)) = &response;
    assert_eq!(placement.id(), made);
    assert_eq!(placement.project_id()?, w.alpha.record(), "in alpha, where the intention is");
    assert_eq!(ops::text(message.content())?, text, "as given");
    let [joined] = &w.alpha.relations_from(made, Some(RelationKind::Concerns)).await?[..] else {
        panic!("one relation joins the response to its intention")
    };
    assert_eq!(
        (joined.to_id()?, joined.status()?, joined.project_id()?, joined.created()?),
        (w.it.0.id(), RelationStatus::Accepted, w.alpha.record(), written.created()?.unix_millis()),
        "written with it, where it is made"
    );
    let holders = sorted(vec![(w.tide, "intention_holder"), (w.reef, "intention_holder")]);
    assert_eq!(told(&w, &response).await?, holders);
    Ok(())
}

/// A response from another project than the intention's names what its writer's project names,
/// though it is made where the intention is placed, as a reply to a message of another project
/// does: a handle each project gives its own principal names the writer's, and a handle only the
/// writer's project has is no refusal.
#[tokio::test]
async fn a_response_names_what_the_project_it_is_written_from_names() -> Result<()> {
    let w = world().await?;
    let person = |graph, handle| ops::ensure_principal(graph, handle, handle, PrincipalKind::Human, None);
    let (alphas_reviewer, betas_reviewer) = (person(&w.alpha, "reviewer").await?, person(&w.beta, "reviewer").await?);
    let lena = person(&w.beta, "lena").await?;
    let made = intentions::respond(&w.beta, w.reef, &w.it, "Ask @reviewer and @lena.").await?;
    let (placement, (message, ..)) = latest(&w).await?;
    assert_eq!(placement.project_id()?, w.alpha.record(), "in alpha, where the intention is");
    assert_ne!(alphas_reviewer, betas_reviewer);
    assert_eq!(
        ops::text(message.content())?,
        format!("Ask {} and {}.", stored(betas_reviewer), stored(lena)),
        "beta's reviewer, and Lena, whom alpha has not"
    );
    let mut named: Vec<EntityId> = w
        .alpha
        .relations_from(made, Some(RelationKind::Mention))
        .await?
        .iter()
        .map(|r| r.to_id())
        .collect::<Result<_, _>>()?;
    named.sort();
    let mut both = vec![betas_reviewer, lena];
    both.sort();
    assert_eq!(named, both);
    Ok(())
}

/// Each change is written with a comment by whoever made it that says in plain words what it was,
/// then the note they added, whose references are named as a message's are: a rewording gives the
/// old title and the new, and the new words; a fulfilment and a withdrawal say how it ended and
/// why, the reason kept on the intention trimmed.
#[tokio::test]
async fn each_change_is_written_with_a_comment_saying_what_it_was_and_the_note_after_it() -> Result<()> {
    let w = world().await?;
    let note = Some("As agreed with @omar.");
    let changed =
        intentions::reword(&w.alpha, w.ines, &w.it, Some("Readers keep their places"), None, None, note).await?;
    assert!(changed);
    let retitled = latest(&w).await?;
    assert_eq!(
        said(&retitled)?,
        (
            format!(
                "Retitled from “Readers keep their place” to “Readers keep their places”.\n\nAs agreed with [[{}]].",
                w.omar
            ),
            w.ines
        )
    );
    assert_eq!(w.it.1 .1.title()?, "Readers keep their places");
    let mention = &w.alpha.relations_from(retitled.0.id(), Some(RelationKind::Mention)).await?;
    assert_eq!(mention.iter().map(|r| r.to_id()).collect::<Result<Vec<_>, _>>()?, vec![w.omar], "the note names Omar");

    let words = "The list stays where I left it,\nand so does the search.";
    intentions::reword(&w.alpha, w.tide, &w.it, None, Some(words), Some(w.ines), None).await?;
    assert_eq!(
        said(&latest(&w).await?)?,
        ("Its words are now:\n\n> The list stays where I left it,\n> and so does the search.".into(), w.tide),
        "impl-tide wrote down Ines's new words"
    );

    intentions::withdraw(&w.alpha, w.ines, &w.it, "  not my intention\n", None, Some("It was the search team's."))
        .await?;
    let withdrawn = said(&latest(&w).await?)?;
    assert_eq!(withdrawn, ("Withdrawn: not my intention\n\nIt was the search team's.".into(), w.ines));
    let closed = w.alpha.component_of::<ClosedView>(&w.it.0).await?.expect("withdrawn");
    assert_eq!(closed.reason()?, Some("not my intention".into()), "the reason, trimmed");

    let other = intentions::create(&w.alpha, w.ines, "Builds stay under a minute", String::new(), None).await?;
    intentions::fulfil(&w.alpha, w.ines, &other, None, None, None).await?;
    let on_other: Vec<String> = comments_on(&w, other.0.id())
        .await?
        .iter()
        .map(|(_, (said, ..))| ops::text(said.content()))
        .collect::<Result<_, _>>()?;
    assert_eq!(on_other, ["Fulfilled."]);
    Ok(())
}

/// Taking an intention off principals retracts their assignments and writes a comment naming
/// those it was taken off, each by a stored reference, which reaches them although they hold it no
/// longer, whoever still holds it, and Ines, whose words it is in; an agent that takes it off
/// itself tells the others and Ines, never itself.
#[tokio::test]
async fn taking_an_intention_off_principals_names_them_and_tells_them_its_holders_and_its_speaker() -> Result<()> {
    let w = world().await?;
    intentions::assign(&w.alpha, w.omar, &w.it, w.omar).await?;
    let note = Some("Not for these sessions.");
    let off = intentions::unassign_from(&w.alpha, w.ines, &w.it, &[w.tide, w.ines, w.reef, w.tide], note).await?;
    assert_eq!(off, [w.tide, w.reef], "each once, and not Ines, who did not hold it");
    assert_eq!(intentions::holders(&w.alpha, w.it.0.id()).await?, vec![w.omar]);
    let taken_off = latest(&w).await?;
    assert_eq!(
        said(&taken_off)?,
        (format!("Taken off {} and {}.\n\nNot for these sessions.", stored(w.tide), stored(w.reef)), w.ines)
    );
    assert_eq!(
        told(&w, &taken_off).await?,
        sorted(vec![(w.tide, "intention_taken_off"), (w.reef, "intention_taken_off"), (w.omar, "intention_holder")])
    );

    intentions::assign(&w.alpha, w.tide, &w.it, w.tide).await?;
    intentions::unassign_from(&w.alpha, w.tide, &w.it, &[w.tide], None).await?;
    let off_itself = latest(&w).await?;
    assert_eq!(said(&off_itself)?, (format!("Taken off {}.", stored(w.tide)), w.tide));
    assert_eq!(told(&w, &off_itself).await?, sorted(vec![(w.omar, "intention_holder"), (w.ines, "intention_speaker")]));
    Ok(())
}

/// A refused act writes neither its change nor its comment: a change by someone whose words the
/// intention is not in, an agent taking it off another principal, a note that names nothing, and a
/// note given to an act that changes nothing, which would otherwise be dropped. An act that changes
/// nothing, given no note, writes nothing and fails nothing.
#[tokio::test]
async fn a_refused_act_writes_neither_its_change_nor_its_comment() -> Result<()> {
    let w = world().await?;
    let (title, words) = (w.it.1 .1.title()?, w.it.1 .2.description()?);
    let by_omar = intentions::reword(&w.alpha, w.omar, &w.it, Some("Omar's title"), None, None, None).await;
    assert!(refusal(by_omar).contains("only they change"));
    assert!(refusal(intentions::withdraw(&w.alpha, w.omar, &w.it, "not wanted", None, None).await)
        .contains("only they change"));
    assert!(refusal(intentions::fulfil(&w.alpha, w.omar, &w.it, None, None, None).await).contains("only they change"));
    let by_tide = intentions::unassign_from(&w.alpha, w.tide, &w.it, &[w.reef], None).await;
    assert!(refusal(by_tide).contains("is for that principal or a person to decide"));
    let naming_nothing = Some("See [[zzzzzzzz]].");
    let unnamed = intentions::reword(&w.alpha, w.ines, &w.it, Some("A new title"), None, None, naming_nothing).await;
    assert!(refusal(unnamed).contains("zzzzzzzz"));
    let unchanged =
        intentions::reword(&w.alpha, w.ines, &w.it, Some(&title), None, None, Some("Same as before.")).await;
    assert!(refusal(unchanged).contains("the note was not written"));
    intentions::unassign_from(&w.alpha, w.ines, &w.it, &[w.omar], None).await?;
    let held_by_none = intentions::unassign_from(&w.alpha, w.ines, &w.it, &[w.omar], Some("Not Omar's.")).await;
    assert!(refusal(held_by_none).contains("the note was not written"));
    assert!(!intentions::reword(&w.alpha, w.ines, &w.it, Some(&title), None, None, None).await?, "nothing changed");

    assert!(comments(&w).await?.is_empty(), "no comment");
    assert_eq!((w.it.1 .1.title()?, w.it.1 .2.description()?), (title, words), "no change");
    assert!(w.alpha.component_of::<EditedView>(&w.it.0).await?.is_none());
    assert!(w.alpha.component_of::<ClosedView>(&w.it.0).await?.is_none());
    let mut holders = intentions::holders(&w.alpha, w.it.0.id()).await?;
    holders.sort();
    let mut both = vec![w.tide, w.reef];
    both.sort();
    assert_eq!(holders, both);
    Ok(())
}

/// An intention withdrawn by someone else while the note of an act is read, here as the act asks for the
/// task the note names, stays withdrawn as it was: a fulfilment and a rewording are each refused as one of
/// a withdrawn intention is, and neither leaves a comment beside the withdrawal's.
#[tokio::test]
async fn an_intention_ended_while_the_note_of_an_act_is_read_stays_as_it_ended() -> Result<()> {
    for (rewords, refused) in
        [(false, "the intention is withdrawn already"), (true, "the intention is withdrawn, and is not reworded")]
    {
        let w = world().await?;
        let filed = ops::CreateTask { title: "Name the page".into(), ..Default::default() };
        let named = ops::create_task(&w.alpha, w.ines, filed).await?.to_base64();
        let (asked_for, there, it, ines) = (named.clone(), w.alpha.clone(), w.it.clone(), w.ines);
        let withdraw = async move { intentions::withdraw(&there, ines, &it, "not wanted", None, None).await };
        let (client, mut withdrawn) = peers::client_with_a_moment(
            &w.daemon,
            move |request| format!("{request:?}").contains(&asked_for),
            withdraw,
        )
        .await?;
        let graph = ProjectGraph::open(client.context_async(DEFAULT_CONTEXT).await?, w.uuid).await?;
        let read: (PlacementView, IntentionParts) = graph.get(w.it.0.id()).await?;
        let note = format!("See [[{named}]].");
        let act = if rewords {
            intentions::reword(&graph, ines, &read, Some("A new title"), None, None, Some(&note)).await.map(drop)
        } else {
            intentions::fulfil(&graph, ines, &read, None, None, Some(&note)).await
        };
        withdrawn.try_recv()??;
        let (now, (_, title, ..)): (PlacementView, IntentionParts) = w.alpha.get(w.it.0.id()).await?;
        let closed = w.alpha.component_of::<ClosedView>(&now).await?.expect("ended");
        assert_eq!(
            (closed.outcome()?.as_deref(), closed.reason()?.as_deref()),
            (Some("withdrawn"), Some("not wanted"))
        );
        assert_eq!(title.title()?, "Readers keep their place");
        assert_eq!(said(&latest(&w).await?)?.0, "Withdrawn: not wanted");
        assert_eq!(refusal(act), refused);
    }
    Ok(())
}

/// The comment an act writes names the principals it took the intention off only where it took it
/// off any, and a reply to it names none of them, though routing tells the intention's holders of
/// it through its thread. Only a comment on an intention names them, and a context that lists under
/// the key anything but principals' ids is refused, naming its message.
#[tokio::test]
async fn only_the_comment_that_takes_an_intention_off_principals_names_them() -> Result<()> {
    let w = world().await?;
    intentions::unassign_from(&w.alpha, w.ines, &w.it, &[w.tide], None).await?;
    let comment = latest(&w).await?;
    let (placement, (_, _, routing)) = &comment;
    let context: Value = routing.context()?.into();
    assert_eq!(context[ops::TAKEN_OFF_KEY], json!([w.tide.to_base64()]));
    assert_eq!(MessageContext::from_view(&comment)?.taken_off, [w.tide]);
    let answering = MessageContext { reply_to: Some(placement.id()), ..Default::default() };
    let reply = ops::post_message(&w.alpha, w.tide, "Understood; I stop.", MessagePriority::Next, answering).await?;
    let reply: (PlacementView, MessageParts) = w.alpha.get(reply).await?;
    let context: Value = reply.1 .2.context()?.into();
    assert!(context.get(ops::TAKEN_OFF_KEY).is_none(), "{context}");
    let planned = routing::plan_for_message(&w.alpha, &reply).await?;
    let told: Vec<(EntityId, NotificationType)> = planned.iter().map(|p| (p.recipient, p.notification_type)).collect();
    let mut expected = vec![(w.ines, NotificationType::Replied), (w.reef, NotificationType::IntentionCommented)];
    expected.sort();
    let mut told = told;
    told.sort();
    assert_eq!(told, expected, "Ines, who wrote the comment, hears the reply as one; impl-tide wrote it");

    let of_no_intention = MessageContext { taken_off: vec![w.reef], ..Default::default() };
    let refused =
        ops::post_message(&w.alpha, w.ines, "impl-reef is off it", MessagePriority::Next, of_no_intention).await;
    assert!(refusal(refused).contains("only as a comment on that intention"));
    let garbled = json!({ops::TAKEN_OFF_KEY: ["impl-reef"]});
    let trx = w.alpha.begin();
    let (placement, said, created, routing) = message::by_hand(w.alpha.project(), w.ines, 1, "Taken off impl-reef.");
    let routing = MessageRouting { context: Json::new(garbled), ..routing };
    let written = trx.create(&(placement, said, created, routing)).await?.0.id();
    trx.commit().await?;
    let written: (PlacementView, MessageParts) = w.alpha.get(written).await?;
    let unread = MessageContext::from_view(&written).map(|_| ());
    assert!(refusal(unread).contains(&written.0.id().to_string()), "it names the message");
    Ok(())
}
