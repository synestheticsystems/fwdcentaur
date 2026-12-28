//! What the words of a touch name: the work it is joined to, what is refused, and how the touch is named
//! from there.

use super::*;
use ankurah::View;
use fwd_core::intentions;
use fwd_core::memories::{NotWork, RelationNotRead, BEARS_ON_KEY};
use fwd_core::messages::MessageParts;
use fwd_core::ops::NamesNothing;

/// The task, the intention and the questions its words name, one asked of no one in particular and one of
/// the person, are kept whole in the order named, each once, in the words and beside them, and each is
/// joined to the touch as to a message that names it, so that the memory is found from it. What stands in
/// backticks is text.
#[tokio::test]
async fn a_touch_keeps_what_its_reason_names() -> Result<()> {
    let w = world().await?;
    let it = memory(&w.widgets, &w.lead().await?, RETRY).await?;
    let task = task(&w, "Cap the backoff").await?;
    let asked = MessageContext { asks_project: true, ..Default::default() };
    let question = ops::post_message(&w.widgets, w.tide, "Which cap?", MessagePriority::Next, asked).await?;
    let asked = MessageContext { to: Some(w.omar.to_base64()), ..Default::default() };
    let of_omar = ops::post_message(&w.widgets, w.tide, "Who set it?", MessagePriority::Next, asked).await?;
    let intention = intentions::create(&w.widgets, w.omar, "Readers keep their place", String::new(), None).await?;
    let intention = intention.0.id();

    let words = [question, task, intention, of_omar, task].map(bracketed).join(" ");
    let (touch, _) = touch(&w, &w.tide().await?, &it, &format!("the cap: {words} `[[as it is]]`"), TEN).await?;
    let whole = [question, task, intention, of_omar, task].map(|id| format!("[[{}]]", id.to_base64())).join(" ");
    assert_eq!(touch.note()?, Some(format!("the cap: {whole} `[[as it is]]`")));
    let via: Value = touch.via()?.into();
    assert_eq!(via[BEARS_ON_KEY], serde_json::json!([question, task, intention, of_omar].map(|id| id.to_base64())));
    assert_eq!(memories::bears_on(&touch)?, [question, task, intention, of_omar]);
    for work in [question, task, intention, of_omar] {
        let [mention] = &w.widgets.relations_to(work, Some(RelationKind::Mention)).await?[..] else {
            panic!("one mention of {work}")
        };
        assert_eq!((mention.from_id()?, mention.created()?), (touch.id(), TEN));
    }
    Ok(())
}

/// From the task a touch names, the relation that joins them leads to the touch, and the touch is named by
/// the memory it is of, which a reader can then show. An attachment is named by its kind, as every other
/// relation is.
#[tokio::test]
async fn a_record_that_names_a_touch_names_it_by_its_memory() -> Result<()> {
    let w = world().await?;
    let it = memory(&w.widgets, &w.lead().await?, RETRY).await?;
    let [attachment] = &w.widgets.relations_from(id(&it), None).await?[..] else { panic!("one relation") };
    let cap = task(&w, "Cap the backoff").await?;
    touch(&w, &w.tide().await?, &it, &bracketed(cap), TEN).await?;
    let [mention] = &w.widgets.relations_to(cap, Some(RelationKind::Mention)).await?[..] else { panic!("one mention") };
    let touched = mention.from_id()?;
    let name = format!("a touch of the memory {}", fwd_core::rules::short_id(&id(&it)));
    let expected = serde_json::json!({"id": touched.to_base64(), "kind": "relation", "name": name});
    assert_eq!(ops::reference_json(&w.widgets, touched).await?, expected);
    let other = ops::describe(&w.widgets, attachment.id()).await?;
    assert_eq!(other, Some((ops::Kind::Relation, "a attached_to relation".into())));
    Ok(())
}

/// A start of an id and a whole id that nothing has, a decision's number that no decision has, empty
/// brackets, a scope, a message that asks nothing, another memory and a file: each refuses the touch
/// by what was typed, and nothing is written.
#[tokio::test]
async fn a_touch_whose_reason_names_nothing_that_exists_is_refused() -> Result<()> {
    let w = world().await?;
    let sam = w.sam().await?;
    let it = memory(&w.widgets, &sam, RETRY).await?;
    let scope = CreateScope { title: "Reconnects".into(), ..Default::default() };
    let scope = bracketed(ops::create_scope(&w.widgets, w.omar, scope).await?);
    let said =
        ops::post_message(&w.widgets, w.tide, "Thirty.", MessagePriority::Next, MessageContext::default()).await?;
    let (said, itself) = (bracketed(said), bracketed(id(&it)));
    let task = bracketed(task(&w, "Cap the backoff").await?);
    let nobodys = format!("[[{}]]", EntityId::random().to_base64());

    let before = w.written().await?;
    for (typed, names) in [
        ("[[zzzzzzzz]]", None),
        (nobodys.as_str(), None),
        ("[[D12]]", None),
        ("[[]]", None),
        (&scope, Some("a scope")),
        (&said, Some("a message that asks nothing")),
        (&itself, Some("a memory")),
        ("[[docs/cli.md]]", Some("a file")),
    ] {
        let words = format!("the cap: {task} {typed}");
        let refused = touch(&w, &sam, &it, &words, TEN).await.map(|_| ()).expect_err("refused");
        match (refused.downcast_ref::<NotWork>(), names) {
            (Some(NotWork::NamesNothing { typed: named, why }), None) => {
                assert_eq!(named, typed);
                let why_is_so = match typed {
                    "[[]]" => matches!(why, NamesNothing::EmptyBrackets),
                    "[[D12]]" => matches!(why, NamesNothing::DecisionNumber(12)),
                    "[[zzzzzzzz]]" => matches!(why, NamesNothing::StartOfAnId { .. }),
                    _ => matches!(why, NamesNothing::Id),
                };
                assert!(why_is_so, "{typed}: {why:?}");
            }
            (Some(NotWork::NamesAnother { typed: named, what }), Some(names)) => {
                assert_eq!((named.as_str(), what.as_str()), (typed, names))
            }
            _ => panic!("{typed}: {refused:?}"),
        }
    }
    assert_eq!(w.written().await?, before);
    Ok(())
}

/// A message that does not say who wrote it and when, as another writer may leave one, is found by its id
/// and cannot be read whole: it is refused as that, and not as one that asks nothing.
#[tokio::test]
async fn a_touch_whose_reason_names_a_message_that_cannot_be_read_says_so() -> Result<()> {
    let w = world().await?;
    let sam = w.sam().await?;
    let it = memory(&w.widgets, &sam, RETRY).await?;
    let asked = MessageContext { asks_project: true, ..Default::default() };
    let whole = ops::post_message(&w.widgets, w.tide, "Which cap?", MessagePriority::Next, asked).await?;
    let (_, (message, _, routing)): (PlacementView, MessageParts) = w.widgets.get(whole).await?;
    let trx = w.widgets.begin();
    let placement = Placement { project: w.widgets.project() };
    let partly = trx.create(&(placement, message.to_model()?, routing.to_model()?)).await?.0.id();
    trx.commit().await?;

    let before = w.written().await?;
    let refused = touch(&w, &sam, &it, &bracketed(partly), TEN).await.map(|_| ()).expect_err("refused");
    match refused.downcast_ref::<NotWork>() {
        Some(NotWork::MessageNotRead { typed }) => assert_eq!(*typed, bracketed(partly)),
        _ => panic!("{refused:?}"),
    }
    assert!(refused.to_string().contains("a message that cannot be read whole"), "{refused}");
    assert_eq!(w.written().await?, before);
    Ok(())
}

/// A start that two records share names too much and not nothing, and is said as it is anywhere else,
/// with both listed.
#[tokio::test]
async fn a_touch_whose_reason_names_two_records_by_one_start_is_refused_naming_both() -> Result<()> {
    let w = world().await?;
    let sam = w.sam().await?;
    let it = memory(&w.widgets, &sam, RETRY).await?;
    let tasks = [task(&w, "Cap the backoff").await?, task(&w, "Retry reads").await?];
    // Two former ids that start alike, one of each task's, so that the start names both.
    let shared = "Zq9xYwVu";
    let trx = w.widgets.begin();
    for (n, record) in tasks.into_iter().enumerate() {
        let former = format!("{shared}{n}{}", &EntityId::random().to_base64()[9..]);
        trx.create(&FormerId { project: w.widgets.project(), former, record }).await?;
    }
    trx.commit().await?;

    let before = w.written().await?;
    let refused = touch(&w, &sam, &it, &format!("the cap: [[{shared}]]"), TEN).await.map(|_| ()).expect_err("refused");
    assert!(refused.downcast_ref::<NotWork>().is_none(), "{refused:?}");
    let said = refused.to_string();
    assert!(said.contains(&format!("`{shared}` starts the ids of 2 entities")), "{said}");
    for task in tasks {
        // Four characters more of the id than were typed of the former one.
        assert!(said.contains(&format!("task {} (formerly", &task.to_base64()[..12])), "{task}: {said}");
    }
    assert_eq!(w.written().await?, before);
    Ok(())
}

/// A list with an id that is no id, one with what is no text, and what is no list, as a writer other
/// than fwd may leave under the key: none is read as a touch that names less, or nothing, and a touch
/// of the same agent in that hour, which would have to be weighed against it, writes nothing.
#[tokio::test]
async fn a_touch_that_does_not_say_what_it_bore_on_as_ids_is_an_error() -> Result<()> {
    let w = world().await?;
    let sam = w.sam().await?;
    let cap = task(&w, "Cap the backoff").await?;
    let whole = cap.to_base64();
    for (n, kept) in
        [serde_json::json!([whole, "no id"]), serde_json::json!([7]), serde_json::json!(whole)].into_iter().enumerate()
    {
        let it = memory(&w.widgets, &sam, &format!("The cap is read {n} times")).await?;
        let trx = w.widgets.begin();
        let mut broken = accepted(&w.widgets, RelationKind::TouchedBy, id(&it), w.sam, TEN);
        broken.via = Json::new(serde_json::json!({ BEARS_ON_KEY: kept }));
        trx.create(&broken).await?;
        trx.commit().await?;

        let [touched] = &memories::touches(&w.widgets, id(&it)).await?[..] else { panic!("one touch") };
        let unread = memories::bears_on(touched).expect_err("not read");
        assert!(
            matches!(&unread, RelationNotRead::Of { memory, relation, .. } if (*memory, *relation) == (id(&it), touched.id()))
        );
        let unread = format!("{:#}", anyhow::Error::from(unread));
        assert!(unread.contains("the work a touch bears on"), "{unread}");
        let before = w.written().await?;
        assert!(touch(&w, &sam, &it, &bracketed(cap), TEN + 1).await.is_err());
        assert_eq!(w.written().await?, before);
    }
    Ok(())
}
