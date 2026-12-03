//! What is done to an intention that whoever works by it must hear of (`fwd_core::intentions`'s
//! acts), on one store in memory holding two projects, alpha and beta: a response is a comment on
//! the intention, made where it is placed; each change is written with a comment that says what it
//! was, the note its writer adds after it; a refused act writes neither; and routing tells the
//! intention's holders, those an act took it off and whoever's words it is in, never its writer.

use ankurah::{policy::DEFAULT_CONTEXT, EntityId};
use ankurah_commons::records::{ClosedView, EditedView};
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;
use fwd_core::durable;
use fwd_core::intentions::{self, Parts};
use fwd_core::model::*;
use fwd_core::ops::{self, MessageContext};
use fwd_core::project_graph::{InProjectView, ProjectGraph};
use fwd_core::routing;
use serde_json::Value;

/// alpha's people, Ines and Omar, and its agent impl-tide; beta's agent impl-reef. Ines said what
/// impl-tide wrote down as the intention `it`, in alpha, which is assigned to impl-tide and
/// impl-reef.
struct World {
    alpha: ProjectGraph,
    beta: ProjectGraph,
    ines: EntityId,
    omar: EntityId,
    tide: EntityId,
    reef: EntityId,
    it: (PlacementView, Parts),
}

async fn world() -> Result<World> {
    let node = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
    let ctx = node.context_async(DEFAULT_CONTEXT).await?;
    let alpha = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "alpha").await?;
    let beta = ProjectGraph::ensure(ctx, uuid::Uuid::new_v4(), "beta").await?;
    let person = |graph, handle: &'static str| ops::ensure_principal(graph, handle, handle, PrincipalKind::Human, None);
    let agent = |graph, handle: &'static str| ops::ensure_principal(graph, handle, handle, PrincipalKind::Agent, None);
    let (ines, omar) = (person(&alpha, "ines").await?, person(&alpha, "omar").await?);
    let (tide, reef) = (agent(&alpha, "impl-tide").await?, agent(&beta, "impl-reef").await?);
    let words = "The list stays where I left it.".to_string();
    let it = intentions::create(&alpha, tide, "Readers keep their place", words, Some(ines)).await?;
    intentions::assign(&alpha, tide, &it, tide).await?;
    intentions::assign(&beta, reef, &it, reef).await?;
    Ok(World { alpha, beta, ines, omar, tide, reef, it })
}

/// The comments on the intention `it`, in alpha, where it is placed, oldest first.
async fn comments(w: &World) -> Result<Vec<MessageView>> {
    let mut on = Vec::new();
    for m in w.alpha.all::<MessageView>().await? {
        if ops::MessageContext::from_view(&m)?.intention_id == Some(w.it.0.id()) {
            on.push(m);
        }
    }
    on.sort_by_key(|m| m.created().unwrap_or(0));
    Ok(on)
}

/// The text of the latest comment on `it`, and who wrote it.
async fn latest(w: &World) -> Result<(String, EntityId)> {
    let on = comments(w).await?;
    let m = on.last().expect("a comment on the intention");
    Ok((ops::text(m.content())?, m.author()?.into()))
}

/// Whom routing tells of the latest comment on `it`, and why, sorted.
async fn told(w: &World) -> Result<Vec<(EntityId, String)>> {
    let on = comments(w).await?;
    let planned = routing::plan_for_message(&w.alpha, on.last().expect("a comment")).await?;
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
    let response: MessageView = w.alpha.get(made).await?;
    assert_eq!(response.project_id()?, w.alpha.record(), "in alpha, where the intention is");
    assert_eq!(ops::text(response.content())?, text, "as given");
    assert_eq!(MessageContext::from_view(&response)?.intention_id, Some(w.it.0.id()));
    assert_eq!(told(&w).await?, sorted(vec![(w.tide, "intention_holder"), (w.reef, "intention_holder")]));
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
    assert_eq!(
        latest(&w).await?,
        (
            format!(
                "Retitled from “Readers keep their place” to “Readers keep their places”.\n\nAs agreed with [[{}]].",
                w.omar
            ),
            w.ines
        )
    );
    assert_eq!(w.it.1 .0.title()?, "Readers keep their places");
    let mention = &w.alpha.relations_from(comments(&w).await?[0].id(), Some(RelationKind::Mention)).await?;
    assert_eq!(mention.iter().map(|r| r.to_id()).collect::<Result<Vec<_>, _>>()?, vec![w.omar], "the note names Omar");

    let words = "The list stays where I left it,\nand so does the search.";
    intentions::reword(&w.alpha, w.tide, &w.it, None, Some(words), Some(w.ines), None).await?;
    assert_eq!(
        latest(&w).await?,
        ("Its words are now:\n\n> The list stays where I left it,\n> and so does the search.".into(), w.tide),
        "impl-tide wrote down Ines's new words"
    );

    intentions::withdraw(&w.alpha, w.ines, &w.it, "  not my intention\n", None, Some("It was the search team's."))
        .await?;
    assert_eq!(latest(&w).await?, ("Withdrawn: not my intention\n\nIt was the search team's.".into(), w.ines));
    let closed = w.alpha.component_of::<ClosedView>(&w.it.0).await?.expect("withdrawn");
    assert_eq!(closed.reason()?, Some("not my intention".into()), "the reason, trimmed");

    let other = intentions::create(&w.alpha, w.ines, "Builds stay under a minute", String::new(), None).await?;
    intentions::fulfil(&w.alpha, w.ines, &other, None, None, None).await?;
    let on_other: Vec<String> = w
        .alpha
        .all::<MessageView>()
        .await?
        .iter()
        .filter(|m| MessageContext::from_view(m).is_ok_and(|c| c.intention_id == Some(other.0.id())))
        .map(|m| ops::text(m.content()))
        .collect::<Result<_, _>>()?;
    assert_eq!(on_other, ["Fulfilled."]);
    Ok(())
}

/// Taking an intention off principals retracts their assignments and writes a comment naming
/// them, each of another project with its project's name, which reaches them although they hold it
/// no longer, whoever still holds it, and Ines, whose words it is in; an agent that takes it off
/// itself tells the others and Ines, never itself.
#[tokio::test]
async fn taking_an_intention_off_principals_names_them_and_tells_them_its_holders_and_its_speaker() -> Result<()> {
    let w = world().await?;
    intentions::assign(&w.alpha, w.omar, &w.it, w.omar).await?;
    let retracted =
        intentions::unassign_from(&w.alpha, w.ines, &w.it, &[w.tide, w.reef], Some("Not for these sessions.")).await?;
    assert_eq!(retracted, 2);
    assert_eq!(intentions::holders(&w.alpha, w.it.0.id()).await?, vec![w.omar]);
    assert_eq!(
        latest(&w).await?,
        ("Taken off @impl-tide and @impl-reef in beta.\n\nNot for these sessions.".into(), w.ines)
    );
    assert_eq!(
        told(&w).await?,
        sorted(vec![(w.tide, "taken_off"), (w.reef, "taken_off"), (w.omar, "intention_holder")])
    );

    intentions::assign(&w.alpha, w.tide, &w.it, w.tide).await?;
    intentions::unassign_from(&w.alpha, w.tide, &w.it, &[w.tide], None).await?;
    assert_eq!(latest(&w).await?, ("Taken off @impl-tide.".into(), w.tide));
    assert_eq!(told(&w).await?, sorted(vec![(w.omar, "intention_holder"), (w.ines, "speaker")]));
    Ok(())
}

/// A refused act writes neither its change nor its comment: a change by someone whose words the
/// intention is not in, an agent taking it off another principal, a note that names nothing, and a
/// note given to an act that changes nothing, which would otherwise be dropped. An act that changes
/// nothing, given no note, writes nothing and fails nothing.
#[tokio::test]
async fn a_refused_act_writes_neither_its_change_nor_its_comment() -> Result<()> {
    let w = world().await?;
    let (title, words) = (w.it.1 .0.title()?, w.it.1 .0.description()?);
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
    assert_eq!((w.it.1 .0.title()?, w.it.1 .0.description()?), (title, words), "no change");
    assert!(w.alpha.component_of::<EditedView>(&w.it.0).await?.is_none());
    assert!(w.alpha.component_of::<ClosedView>(&w.it.0).await?.is_none());
    let mut holders = intentions::holders(&w.alpha, w.it.0.id()).await?;
    holders.sort();
    let mut both = vec![w.tide, w.reef];
    both.sort();
    assert_eq!(holders, both);
    Ok(())
}

/// The comment an act writes is no reply and names the principals it took the intention off only
/// where it took it off any; a reply to it names its intention and none of them.
#[tokio::test]
async fn only_the_comment_that_takes_an_intention_off_principals_names_them() -> Result<()> {
    let w = world().await?;
    intentions::unassign_from(&w.alpha, w.ines, &w.it, &[w.tide], None).await?;
    let comment = comments(&w).await?.pop().expect("the comment");
    let context: Value = comment.context()?.into();
    assert_eq!(context[ops::TAKEN_OFF_KEY], serde_json::json!([w.tide.to_base64()]));
    let answering = MessageContext { reply_to: Some(comment.id()), ..Default::default() };
    let reply = ops::post_message(&w.alpha, w.tide, "Understood; I stop.", Priority::Next, answering).await?;
    let reply: MessageView = w.alpha.get(reply).await?;
    let context: Value = reply.context()?.into();
    assert!(context.get(ops::TAKEN_OFF_KEY).is_none(), "{context}");
    assert_eq!(MessageContext::from_view(&reply)?.intention_id, Some(w.it.0.id()));
    let planned = routing::plan_for_message(&w.alpha, &reply).await?;
    let told: Vec<(EntityId, NotificationType)> = planned.iter().map(|p| (p.recipient, p.notification_type)).collect();
    let mut expected = vec![(w.ines, NotificationType::Replied), (w.reef, NotificationType::IntentionCommented)];
    expected.sort();
    let mut told = told;
    told.sort();
    assert_eq!(told, expected, "Ines, who wrote the comment, hears the reply as one; impl-tide wrote it");
    Ok(())
}
