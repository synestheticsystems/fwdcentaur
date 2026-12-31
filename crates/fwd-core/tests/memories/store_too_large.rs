use super::*;
use fwd_core::intentions;
use fwd_core::ops::{CreateDecision, CreateScope, CreateTask, Kind};
use fwd_core::project_graph::RELATIONS_PER_READ;

/// Every read of a memory, on `w`, as an agent of the session s1 and through a command and a message:
/// what each finds of `expected`, the memories the store holds, all of them impl-sam's and each touched
/// `touched` times.
async fn every_read_finds(w: &World, expected: &[&PlacedMemory], touched: usize) -> Result<()> {
    let sam = w.sam().await?;
    let ids = BTreeSet::from_iter(expected.iter().map(|m| id(m)));
    assert_eq!(BTreeSet::from_iter(attached(w, &sam).await?), ids, "attached to the agent");
    let session = memories::attached_to_any(&w.widgets, sam.session().expect("a session")).await?;
    assert_eq!(BTreeSet::from_iter(session.listed.iter().map(|a| id(&a.memory))), ids, "to its session");
    let project = memories::of_project(&w.widgets).await?;
    assert_eq!(BTreeSet::from_iter(project.listed.iter().map(|(m, _)| id(m))), ids, "of the project");
    for memory in expected {
        assert_eq!(attached_to(w, memory).await?, [w.sam], "where it stands");
        let touches = memories::touches(&w.widgets, id(memory)).await?;
        assert_eq!(touches.len(), touched, "its touches");
        let start = fwd_core::rules::short_id(&id(memory));
        for graph in [&w.widgets, &w.relay] {
            assert_eq!(ops::resolve_id(graph, &start, &[Kind::Memory]).await?, id(memory), "by its start");
            assert_eq!(ops::kind_of(graph, id(memory)).await?, Some(Kind::Memory), "by its id");
            let text = format!("see [[{start}]]");
            ops::post_message(graph, w.lead, &text, MessagePriority::Later, MessageContext::default()).await?;
        }
    }
    // An id that starts as nothing does is looked for among the records of every kind and project.
    let nothing = refusal(ops::resolve_id(&w.widgets, "zzzzzzzz", ops::ANY).await);
    assert!(nothing.contains("no task") && nothing.contains("memory"), "{nothing}");
    let unknown =
        ops::post_message(&w.widgets, w.lead, "[[zzzzzzzz]]", MessagePriority::Later, MessageContext::default());
    assert!(refusal(unknown.await).contains("names nothing"));
    Ok(())
}

/// Makes what a store in use holds before its first memory: an intention, whose placement a memory has
/// too, a relation, never dated, and a record of each kind an id names and of a former id, so that every
/// property that a typed id is looked for by has a column. No relation has a time of a last use, so a read
/// that selected by it would fail here.
async fn before_the_first_memory(w: &World) -> Result<()> {
    let it = intentions::create(&w.widgets, w.omar, "Readers keep their place", String::new(), None).await?;
    intentions::assign(&w.widgets, w.lead, &it, w.lead).await?;
    ops::create_task(&w.widgets, w.omar, CreateTask { title: "Cap the backoff".into(), ..Default::default() }).await?;
    let decision = CreateDecision { title: "Reads retry".into(), decision: "They do".into(), ..Default::default() };
    ops::create_decision(&w.widgets, w.omar, decision).await?;
    ops::create_scope(&w.widgets, w.omar, CreateScope { title: "Reconnects".into(), ..Default::default() }).await?;
    ops::post_message(&w.widgets, w.omar, "Which cap?", MessagePriority::Next, MessageContext::default()).await?;
    let trx = w.widgets.begin();
    let former = EntityId::from_bytes([7; 32]).to_base64();
    trx.create(&FormerId { project: w.widgets.project(), former, record: it.0.id() }).await?;
    trx.create(&CodeAnchor {
        project: w.widgets.project(),
        repo: EntityId::from_bytes([8; 32]),
        path: "src/net/ws.rs".into(),
        anchor_key: None,
        span_key: None,
        basis_blob: None,
        head_blob: None,
        index_blob: None,
        nearest_blob: None,
        basis_patch: None,
        blob_sha: None,
        commit_sha: None,
        side: DiffSide::Worktree,
        start_line: 0,
        end_line: 0,
        whole_file: Some(true),
        anchored_text: String::new(),
        context_before: String::new(),
        context_after: String::new(),
        pieces: Json::new(serde_json::json!([])),
        symbol_path: None,
        created_by: Ref::new(w.omar),
        created: 0,
    })
    .await?;
    Ok(trx.commit().await?)
}

/// A store in use, which holds more records than SQLite takes values in one statement. Before its
/// first memory, before the first touch of it and after, every read answers, those that compare a new
/// memory with what the project holds and that attach one among them, where one that named a
/// property no record carries yet would load the whole store in one statement and fail.
#[tokio::test]
async fn every_read_of_a_memory_answers_on_a_store_too_large_to_read_whole_before_and_after_the_first_one() -> Result<()>
{
    let (store, cap) = common::store_to_cap().await?;
    let w = world_over(store).await?;
    before_the_first_memory(&w).await?;
    cap.lower().await?;

    every_read_finds(&w, &[], 0).await?;
    let first = memory(&w.widgets, &w.sam().await?, RETRY).await?;
    every_read_finds(&w, &[&first], 0).await?;
    let refused = refusal(memory(&w.widgets, &w.tide().await?, RETRY).await);
    assert!(refused.contains(&fwd_core::rules::short_id(&id(&first))), "{refused}");
    attach(&w.widgets, &w.sam().await?, &first).await?;
    let occasion = memories::Occasion { words: "the reconnect", scope: None, at: fwd_core::now_ms() };
    memories::touch(&w.widgets, &w.sam().await?, std::slice::from_ref(&first), occasion).await?;
    every_read_finds(&w, &[&first], 1).await?;
    Ok(())
}

/// A project that holds more attachments of memories than SQLite takes values in one statement, so that
/// one read of them all fails: a sentence is compared with every memory, and a new one is written down.
#[tokio::test]
async fn a_new_memory_is_compared_with_every_one_of_a_project_that_holds_too_many_to_read_at_once() -> Result<()> {
    let (store, cap) = common::store_to_cap().await?;
    let w = world_over(store).await?;
    let sam = w.sam().await?;
    let first = memory(&w.widgets, &sam, RETRY).await?;
    let trx = w.widgets.begin();
    for at in 0..RELATIONS_PER_READ as i64 + 200 {
        trx.create(&accepted(&w.widgets, RelationKind::AttachedTo, id(&first), w.tide, at)).await?;
    }
    trx.commit().await?;
    let last = memory(&w.widgets, &sam, "The backoff has a cap").await?;
    cap.lower_to(RELATIONS_PER_READ as i32 + 50).await?;
    assert!(w.widgets.fetch::<RelationView>("kind = 'attached_to'").await.is_err(), "too many for one read");

    let read = w.widgets.relations_of_kind(RelationKind::AttachedTo).await?;
    assert_eq!(read.len(), RELATIONS_PER_READ + 202);
    assert_eq!(read.iter().map(|r| r.id()).collect::<BTreeSet<_>>().len(), read.len(), "each once");
    for held in [&first, &last] {
        let refused = refusal(memory(&w.widgets, &sam, &held.1 .1.title()?).await);
        assert!(refused.contains(&fwd_core::rules::short_id(&id(held))), "{refused}");
    }
    let made =
        memories::create(&w.widgets, &sam, NewMemory { title: "It is read once", why: RETRY_WHY, description: "" });
    assert!(made.await?.not_compared.is_empty());
    Ok(())
}
