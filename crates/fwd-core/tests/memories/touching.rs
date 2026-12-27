use super::*;
use ankurah::changes::ChangeSet;
use ankurah::signals::Subscribe;
use ankurah::View;
use fwd_core::intentions;
use fwd_core::memories::{NotWork, Occasion, RelationNotRead, Touch, BEARS_ON_KEY};
use fwd_core::messages::MessageParts;
use fwd_core::ops::{CreateScope, CreateTask, NamesNothing};
use fwd_core::routing;
use std::sync::{Arc, Mutex};
use tokio::runtime::Handle;
use tokio::task::block_in_place;

const HOUR: i64 = 3_600_000;
/// The start of an hour of the clock: 2023-11-14 22:00 UTC.
const TEN: i64 = 1_699_999_200_000;

/// What touching `it` alone at `at`, for `words`, came to: the touch, and whether it was written.
async fn touch(w: &World, actor: &Actor, it: &PlacedMemory, words: &str, at: i64) -> Result<(RelationView, bool)> {
    let occasion = Occasion { words, scope: None, at };
    let mut touches = memories::touch(&w.widgets, actor, std::slice::from_ref(it), occasion).await?;
    Ok(match touches.pop() {
        Some(Touch::Written(r)) => (r, true),
        Some(Touch::Covered(r)) => (r, false),
        None => panic!("nothing came of the touch"),
    })
}

/// A task of widgets titled `title`.
async fn task(w: &World, title: &str) -> Result<EntityId> {
    ops::create_task(&w.widgets, w.omar, CreateTask { title: title.into(), ..Default::default() }).await
}

/// `id` as a text names it: by its first characters, in double brackets.
fn bracketed(id: EntityId) -> String {
    format!("[[{}]]", fwd_core::rules::short_id(&id))
}

/// When `it` was last used in the session of each principal it is attached to, by its attachment.
async fn last_uses(w: &World, it: &PlacedMemory) -> Result<BTreeMap<EntityId, Option<i64>>> {
    let standing = memories::standing(&w.widgets, it).await?;
    standing.attached.iter().map(|r| Ok((r.to_id()?, r.last_used()?))).collect()
}

/// A touch of a memory that is not attached to the toucher.
#[tokio::test]
async fn a_touch_says_who_when_in_which_scope_and_what_for() -> Result<()> {
    let w = world().await?;
    let it = memory(&w.widgets, &w.lead().await?, RETRY).await?;
    let scope = CreateScope { title: "Reconnects".into(), ..Default::default() };
    let scope = ops::create_scope(&w.widgets, w.omar, scope).await?;
    let occasion = Occasion { words: " the cap on the backoff\n", scope: Some(scope), at: TEN };
    let touches = memories::touch(&w.widgets, &w.tide().await?, std::slice::from_ref(&it), occasion).await?;
    let [Touch::Written(touch)] = &touches[..] else { panic!("one touch written: {touches:?}") };
    assert_eq!((touch.kind()?, touch.from_id()?, touch.to_id()?), (RelationKind::TouchedBy, id(&it), w.tide));
    assert_eq!((touch.created_by()?.id()?, touch.status()?), (w.tide, RelationStatus::Accepted));
    assert_eq!((touch.created()?, touch.note()?), (TEN, Some("the cap on the backoff".into())));
    let via: Value = touch.via()?.into();
    assert_eq!(via, serde_json::json!({"actor_id": w.tide.to_base64(), ops::WRITTEN_IN_KEY: scope.to_base64()}));
    Ok(())
}

/// The task, the intention and the questions its words name, one asked of no one in particular and one
/// of the person, are kept whole in the order named, each once, in the words and beside them, and each is joined to the touch as to a message that names
/// it, so that the memory is found from it. What stands in backticks is text.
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

/// The lead's touch at the start of an hour, made as its principal of relay, stands for its next at
/// that hour's end as that of widgets; one a millisecond before the hour does not; and another
/// agent's touch stands for none of the lead's.
#[tokio::test]
async fn a_second_touch_within_the_hour_adds_none_and_one_after_it_adds_another() -> Result<()> {
    let w = world().await?;
    let (lead, sam) = (w.lead().await?, w.sam().await?);
    let covered = memory(&w.widgets, &lead, RETRY).await?;
    related_at(&w.widgets, RelationKind::TouchedBy, id(&covered), w.lead_in_relay, TEN).await?;
    let before = w.written().await?;
    let (standing, written) = touch(&w, &lead, &covered, "the reconnect", TEN + HOUR - 1).await?;
    assert_eq!((standing.to_id()?, written), (w.lead_in_relay, false));
    assert_eq!(w.written().await?, before, "nothing was written");
    assert!(touch(&w, &sam, &covered, "the reconnect", TEN + 1).await?.1, "another agent's");

    let past = memory(&w.widgets, &lead, "The backoff has a cap").await?;
    related_at(&w.widgets, RelationKind::TouchedBy, id(&past), w.lead, TEN - 1).await?;
    related_at(&w.widgets, RelationKind::TouchedBy, id(&past), w.sam, TEN).await?;
    let (latest, written) = touch(&w, &lead, &past, "the reconnect", TEN + 1).await?;
    assert!(written);
    let every = memories::touches(&w.widgets, id(&past)).await?;
    assert_eq!(every.len(), 3);
    assert_eq!(every[0].id(), latest.id(), "the last made first");
    Ok(())
}

/// Within one hour the lead touches a memory for a task, for that task again and for nothing by name, for
/// another task alone, and then for the first again and for both, which its touches of the hour name
/// between them and the last of them does not: each that names nothing new leaves the last touch written.
#[tokio::test]
async fn a_second_touch_in_the_same_clock_hour_is_written_only_if_it_names_something_new() -> Result<()> {
    let w = world().await?;
    let lead = w.lead().await?;
    let it = memory(&w.widgets, &lead, RETRY).await?;
    let (cap, retry) = (task(&w, "Cap the backoff").await?, task(&w, "Retry reads").await?);
    let both = format!("{} {}", bracketed(retry), bracketed(cap));
    let steps = [
        (bracketed(cap), true),
        (format!("again {}", bracketed(cap)), false),
        ("the reconnect".to_string(), false),
        (bracketed(retry), true),
        (bracketed(cap), false),
        (both, false),
    ];
    let mut last = None;
    for (minute, (words, wanted)) in steps.iter().enumerate() {
        let (r, written) = touch(&w, &lead, &it, words, TEN + minute as i64 * 60_000).await?;
        assert_eq!(written, *wanted, "{words}");
        match written {
            true => last = Some(r.id()),
            false => assert_eq!(Some(r.id()), last, "the last touch stands: {words}"),
        }
    }
    let every = memories::touches(&w.widgets, id(&it)).await?;
    let named = every.iter().map(memories::bears_on).collect::<Result<Vec<_>, _>>()?;
    assert_eq!(named, [[retry], [cap]], "with all it names");
    assert_eq!(last_uses(&w, &it).await?[&w.lead], Some(TEN + 3 * 60_000), "as the last that was written");
    Ok(())
}

/// A subagent's touch is when the memory was last used in its session, its own thread's principals
/// in both projects among them, though the memory is not attached to the subagent itself; the
/// attachment of another session, and one that ended, keep what they had.
#[tokio::test]
async fn a_touch_by_a_subagent_is_the_last_touch_for_its_whole_session_and_for_no_other() -> Result<()> {
    let w = world().await?;
    let it = memory(&w.widgets, &w.tide().await?, RETRY).await?;
    memories::attach(&w.widgets, &w.sam().await?, &it).await?;
    memories::detach(&w.widgets, &w.sam().await?, std::slice::from_ref(&it), &[], "the lead's").await?;
    for principal in [w.lead, w.lead_in_relay] {
        related_at(&w.widgets, RelationKind::AttachedTo, id(&it), principal, 10).await?;
    }
    touch(&w, &w.sam().await?, &it, "the reconnect", TEN).await?;
    let at = Some(TEN);
    let expected = BTreeMap::from([(w.lead, at), (w.lead_in_relay, at), (w.tide, None)]);
    assert_eq!(last_uses(&w, &it).await?, expected);
    assert_eq!(memories::standing(&w.widgets, &it).await?.detached[0].last_used()?, None);
    Ok(())
}

/// impl-sam's touch, written after the lead's, was made an hour before it: the attachment that the lead's
/// dated keeps the later time, and one that no touch had dated takes impl-sam's.
#[tokio::test]
async fn the_time_of_the_last_use_never_goes_back() -> Result<()> {
    let w = world().await?;
    let it = memory(&w.widgets, &w.lead().await?, RETRY).await?;
    touch(&w, &w.lead().await?, &it, "the reconnect", TEN + HOUR).await?;
    memories::attach(&w.widgets, &w.sam().await?, &it).await?;
    assert!(touch(&w, &w.sam().await?, &it, "the reconnect", TEN).await?.1);
    assert_eq!(last_uses(&w, &it).await?, BTreeMap::from([(w.lead, Some(TEN + HOUR)), (w.sam, Some(TEN))]));
    Ok(())
}

/// A listener on the project's relations, which is called as the commit that brings the touch ends and
/// before whatever would follow it, finds in the store the touch, its mention of the task and the time on
/// the memory's attachment: one transaction wrote the three.
#[tokio::test(flavor = "multi_thread")]
async fn a_touch_its_ties_and_the_time_of_the_last_use_are_written_in_one_transaction() -> Result<()> {
    let w = world().await?;
    let it = memory(&w.widgets, &w.lead().await?, RETRY).await?;
    let cap = task(&w, "Cap the backoff").await?;
    let relations = w.widgets.query_all::<RelationView>()?;
    relations.wait_initialized().await?;
    let stored_when_heard = Arc::new(Mutex::new(Vec::new()));
    let (heard, graph, store) = (stored_when_heard.clone(), w.widgets.clone(), Handle::current());
    let _listening = relations.subscribe(move |_: ChangeSet<RelationView>| {
        let stored = async || {
            let mut stored = BTreeMap::new();
            for r in graph.all::<RelationView>().await? {
                stored.insert(r.kind()?, r.last_used()?);
            }
            anyhow::Ok(stored)
        };
        heard.lock().expect("not poisoned").push(block_in_place(|| store.block_on(stored())).ok());
    });

    touch(&w, &w.lead().await?, &it, &bracketed(cap), TEN).await?;
    let all_three = BTreeMap::from([
        (RelationKind::AttachedTo, Some(TEN)),
        (RelationKind::TouchedBy, None),
        (RelationKind::Mention, None),
    ]);
    assert_eq!(*stored_when_heard.lock().expect("not poisoned"), [Some(all_three)], "heard of once, with all three");
    Ok(())
}

/// Two memories of relay in one touch, the second of them attached by a relation that widgets recorded,
/// which a transaction of relay may not date: neither is touched, no tie to the task is left, and the
/// first's attachment is not dated.
#[tokio::test]
async fn several_memories_of_one_project_are_touched_in_one_transaction() -> Result<()> {
    let w = world().await?;
    let in_relay = Actor::read(&w.relay, w.lead_in_relay, Holder::Agent(LEAD)).await?;
    let first = memory(&w.relay, &in_relay, "The relay drops a late ack").await?;
    let second = memory(&w.relay, &in_relay, "The relay closes an idle connection").await?;
    memories::detach(&w.relay, &in_relay, std::slice::from_ref(&second), &[], "merged").await?;
    related_at(&w.widgets, RelationKind::AttachedTo, id(&second), w.lead_in_relay, 10).await?;
    let cap = task(&w, "Cap the backoff").await?;

    let before = w.written().await?;
    let words = bracketed(cap);
    let occasion = Occasion { words: &words, scope: None, at: TEN };
    assert!(memories::touch(&w.widgets, &w.lead().await?, &[first.clone(), second], occasion).await.is_err());
    assert_eq!(w.written().await?, before);
    assert_eq!(last_uses(&w, &first).await?, BTreeMap::from([(w.lead_in_relay, None)]));
    Ok(())
}

/// A memory of widgets that a touch of the hour covers, then one of relay that cannot be written, as when
/// widgets recorded its attachment: the error tells of no memory touched. With another of widgets beside
/// them, which was written before relay's failed, it names that one alone.
#[tokio::test]
async fn a_touch_that_failed_names_no_memory_that_a_touch_covered_as_touched() -> Result<()> {
    let w = world().await?;
    let lead = w.lead().await?;
    let covered = memory(&w.widgets, &lead, RETRY).await?;
    let written = memory(&w.widgets, &lead, "The backoff has a cap").await?;
    let failing = memory(&w.relay, &w.tide().await?, "The relay drops a late ack").await?;
    related_at(&w.widgets, RelationKind::AttachedTo, id(&failing), w.lead_in_relay, 10).await?;
    touch(&w, &lead, &covered, "the reconnect", TEN).await?;

    let before = w.written().await?;
    let occasion = Occasion { words: "the reconnect", scope: None, at: TEN + 1 };
    let given = [covered, failing, written];
    let none = refusal(memories::touch(&w.widgets, &lead, &given[..2], occasion).await);
    assert!(!none.contains("touched: "), "{none}");
    assert_eq!(w.written().await?, before);
    let partly =
        refusal(memories::touch(&w.widgets, &lead, &[&given[..1], &given[2..], &given[1..2]].concat(), occasion).await);
    let [_, failing, written] = given.each_ref().map(|it| fwd_core::rules::short_id(&id(it)));
    let said = format!("touched: {written}; not touched, since a later project's failed: {failing}: ");
    assert!(partly.starts_with(&said), "{partly}");
    Ok(())
}

/// A touch, its mention of a task assigned to someone, and the memory's attachment tell no one, neither
/// the assignee nor the triage agent of the project, who hears of what is only proposed.
#[tokio::test]
async fn a_touch_and_its_ties_tell_no_one() -> Result<()> {
    let w = world().await?;
    let it = memory(&w.widgets, &w.lead().await?, RETRY).await?;
    let cap = task(&w, "Cap the backoff").await?;
    ops::assign(&w.widgets, w.omar, cap, Some(w.tide)).await?;
    let (triage, whole) = (Some(AgentRole::Triage), Some(ops::Serves::ProjectWide));
    ops::add_principal(&w.widgets, "triage-wren", triage, whole, None, None, None).await?;
    let (touched, _) = touch(&w, &w.sam().await?, &it, &bracketed(cap), TEN).await?;
    let of_the_touch = w.widgets.relations_from(touched.id(), None).await?;
    assert_eq!(of_the_touch.len(), 1, "its mention");
    for r in of_the_touch.iter().chain(&w.widgets.relations_from(id(&it), None).await?) {
        assert!(routing::plan_for_relation(&w.widgets, r).await?.is_empty(), "{:?}", r.kind()?);
    }
    Ok(())
}

/// A relation's JSON says when a memory was last used on its attachment alone, and there once it was: no
/// other relation prints more than it did.
#[tokio::test]
async fn a_relation_says_when_it_was_last_used_only_where_that_is_set() -> Result<()> {
    let w = world().await?;
    let it = memory(&w.widgets, &w.lead().await?, RETRY).await?;
    let printed = async || {
        let mut said = BTreeMap::new();
        for r in w.widgets.all::<RelationView>().await? {
            said.insert(r.kind()?, ops::json_of_relation(&r)?.get("last_used").cloned());
        }
        anyhow::Ok(said)
    };
    assert_eq!(printed().await?, BTreeMap::from([(RelationKind::AttachedTo, None)]));
    touch(&w, &w.lead().await?, &it, &bracketed(task(&w, "Cap the backoff").await?), TEN).await?;
    let expected = BTreeMap::from([
        (RelationKind::AttachedTo, Some(serde_json::json!(TEN))),
        (RelationKind::TouchedBy, None),
        (RelationKind::Mention, None),
    ]);
    assert_eq!(printed().await?, expected);
    Ok(())
}

/// Of two that came to the lead one after the other, a touch of the first leaves it second.
#[tokio::test]
async fn no_touch_moves_a_row() -> Result<()> {
    let w = world().await?;
    let lead = w.lead().await?;
    let mut made = Vec::new();
    for (title, came) in [("first", 10), ("last", 20)] {
        let it = memory(&w.widgets, &w.tide().await?, title).await?;
        related_at(&w.widgets, RelationKind::AttachedTo, id(&it), w.lead, came).await?;
        made.push(it);
    }
    let order = [id(&made[1]), id(&made[0])];
    assert_eq!(attached(&w, &lead).await?, order);
    touch(&w, &lead, &made[0], "the reconnect", TEN).await?;
    assert_eq!(attached(&w, &lead).await?, order);
    Ok(())
}

/// One occasion touches several memories, of two projects, each once. Where one of them has ended, or
/// the words name nothing, none is touched in either project; nor by a person, nor for nothing.
#[tokio::test]
async fn one_occasion_touches_several_memories_or_none() -> Result<()> {
    let w = world().await?;
    let lead = w.lead().await?;
    let in_relay = Actor::read(&w.relay, w.lead_in_relay, Holder::Agent(LEAD)).await?;
    let here = memory(&w.widgets, &lead, RETRY).await?;
    let there = memory(&w.relay, &in_relay, "The relay drops a late ack").await?;
    let ended = memory(&w.widgets, &lead, "The backoff has a cap").await?;
    end(&w.widgets, &ended, "withdrawn").await?;

    let occasion = |words| Occasion { words, scope: None, at: TEN };
    let before = w.written().await?;
    let both = [there.clone(), here.clone(), there.clone()];
    let with_ended = [there.clone(), ended];
    for (actor, given, words, said) in [
        (&lead, &with_ended[..], "the reconnect", "was withdrawn"),
        (&lead, &both[..], "see [[zzzzzzzz]]", "names nothing"),
        (&lead, &both[..], " \n", "--for cannot be blank"),
        (&w.omar().await?, &both[..], "the reconnect", "a memory is attached to an agent's session"),
    ] {
        let refused = refusal(memories::touch(&w.widgets, actor, given, occasion(words)).await);
        assert!(refused.contains(said), "{refused}");
    }
    assert_eq!(w.written().await?, before);

    let touches = memories::touch(&w.widgets, &lead, &both, occasion("the reconnect")).await?;
    let of = |t: &Touch| match t {
        Touch::Written(r) => Ok((r.from_id()?, r.project_id()?)),
        Touch::Covered(_) => anyhow::bail!("not written"),
    };
    let made = touches.iter().map(of).collect::<Result<Vec<_>>>()?;
    assert_eq!(made, [(id(&there), w.relay.record()), (id(&here), w.widgets.record())], "each once, where it lives");
    Ok(())
}
