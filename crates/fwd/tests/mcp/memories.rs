//! A thread's memories and its session's ages through the tools made of `fwd memory` and `fwd session
//! fading`: each call acts and reads as the thread that makes it.

use super::*;

const RETRY: &str = "Reads alone are retried";
const WHY: &str = "a write sent again made two records";

/// The ids of the records of a list, in its order.
fn ids(list: &Value) -> Vec<&str> {
    list.as_array().into_iter().flatten().filter_map(|record| record["id"].as_str()).collect()
}

/// What a thread writes down it finds again by its later calls, as its own and as its session's, until it
/// lets it go; and a text is taken as it is given, `-` among them, which the command line reads as standard
/// input.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_keeps_a_memory_from_one_call_to_the_next() -> Result<()> {
    early_in_an_hour();
    let s = Scratch::new()?;
    let client = s.client().await?;
    let t = Thread::top("019f2d3a-0000-7000-8000-0000000000f1");
    assert_eq!(ok(&client, &t, "memory_list", json!({})).await?, json!([]));
    assert_eq!(s.bound_to(&t.subject())?.len(), 1, "a read of its own memories makes the thread's principal");

    let written = json!({"title": RETRY, "why": WHY, "description": "-"});
    let id = made(&ok(&client, &t, "memory_create", written).await?);
    for args in [json!({}), json!({"session": true}), json!({"all": true})] {
        let listed = ok(&client, &t, "memory_list", args.clone()).await?;
        assert_eq!(ids(&listed), [&id], "{args}");
        assert_eq!(listed[0]["attached_to_you"], true, "{args}");
    }
    let shown = ok(&client, &t, "memory_show", json!({"id": id})).await?;
    assert_eq!((&shown["title"], &shown["why"], &shown["description"]), (&json!(RETRY), &json!(WHY), &json!("-")));

    let touched = ok(&client, &t, "memory_touch", json!({"for": "the reconnect test", "ids": [id]})).await?;
    assert_eq!((&touched[0]["written"], &touched[0]["touch"]["for"]), (&json!(true), &json!("the reconnect test")));
    let touches = ok(&client, &t, "memory_show", json!({"id": id})).await?["touches"].clone();
    assert_eq!((&touches["count"], &touches["last"][0]["for"]), (&json!(1), &json!("the reconnect test")));

    // A memory it wrote is attached to it alone: a thread of another session attaches it to itself.
    let other = Thread::top("019f2d3a-0000-7000-8000-0000000000f2");
    let attached = ok(&client, &other, "memory_attach", json!({"ids": [id]})).await?;
    assert_eq!(attached[0]["record"]["from"], json!(id), "{attached}");
    assert_eq!(ids(&ok(&client, &other, "memory_list", json!({})).await?), [&id]);

    let detached = ok(&client, &t, "memory_detach", json!({"reason": "The library retries", "ids": [id]})).await?;
    let mine = s.bound_to(&t.subject())?[0]["id"].clone();
    assert_eq!((&detached[0]["id"], &detached[0]["detached_from"][0]["id"]), (&json!(id), &mine), "{detached}");
    assert_eq!(ok(&client, &t, "memory_list", json!({})).await?, json!([]));
    assert_eq!(ids(&ok(&client, &other, "memory_list", json!({})).await?), [&id], "the other thread keeps it");
    let detached = ok(&client, &t, "memory_show", json!({"id": id})).await?["detached_from"].clone();
    assert_eq!((&detached[0]["id"], &detached[0]["reason"]), (&mine, &json!("The library retries")));
    Ok(())
}

/// Reading what a project has learned, and one memory of it, is no read about the caller: it is answered to a
/// thread that no principal is bound to, as the command line prints it, and binds none, which is why
/// `memory_show` is marked as only reading.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_with_no_principal_reads_a_projects_memories_and_is_made_none() -> Result<()> {
    let s = Scratch::new()?;
    let client = s.client().await?;
    let writer = Thread::top("019f2d3a-0000-7000-8000-0000000000f3");
    let id = made(&ok(&client, &writer, "memory_create", json!({"title": RETRY, "why": WHY})).await?);
    let before = s.json(&["principal", "list", "--all"])?;

    let reader = Thread::top("019f2d3a-0000-7000-8000-0000000000f4");
    let listed = ok(&client, &reader, "memory_list", json!({"all": true})).await?;
    assert_eq!((ids(&listed), &listed[0]["attached_to_you"]), (vec![id.as_str()], &json!(false)));
    assert_eq!(listed, s.json(&["memory", "list", "--all"])?);
    let shown = ok(&client, &reader, "memory_show", json!({"id": id})).await?;
    assert_eq!((&shown["id"], &shown["why"]), (&json!(id), &json!(WHY)));
    assert_eq!(shown, s.json(&["memory", "show", &id])?);
    assert_eq!(s.json(&["principal", "list", "--all"])?, before, "the reads made and stamped no principal");
    Ok(())
}

/// What a thread's session holds, of the thread's own and of one it spawned, each thing with its age: read by
/// either thread as its own, and by a thread of another session that names it, which is made no principal.
#[tokio::test(flavor = "multi_thread")]
async fn a_threads_own_session_is_read_with_its_ages() -> Result<()> {
    early_in_an_hour();
    let s = Scratch::new()?;
    let client = s.client().await?;
    let lead = Thread::top("019f2d3a-0000-7000-8000-0000000000f5");
    let spawned = Thread::spawned("019f2d3a-0000-7000-8000-0000000000f6", &lead);
    let first = ok(&client, &lead, "session_fading", json!({})).await?;
    assert_eq!((&first["session"], &first["things"]), (&json!(format!("codex:{}", lead.session)), &json!([])));
    assert_eq!(s.bound_to(&lead.subject())?.len(), 1, "a read of its own session makes the thread's principal");

    let memory = made(&ok(&client, &spawned, "memory_create", json!({"title": RETRY, "why": WHY})).await?);
    let task = made(&ok(&client, &lead, "task_create", json!({"title": "Cap the backoff"})).await?);
    ok(&client, &lead, "task_start", json!({"id": task})).await?;
    let held = ok(&client, &lead, "session_fading", json!({})).await?;
    let mut things: Vec<_> = (held["things"].as_array().into_iter().flatten())
        .map(|thing| (thing["id"].as_str(), thing["fading"].as_str(), thing["age"]["active_hours"].as_i64()))
        .collect();
    things.sort();
    let mut expected = [&memory, &task].map(|id| (Some(id.as_str()), Some("stands"), Some(0)));
    expected.sort();
    assert_eq!(things, expected, "{held}");
    assert_eq!(ok(&client, &spawned, "session_fading", json!({})).await?, held);

    let reader = Thread::top("019f2d3a-0000-7000-8000-0000000000f7");
    assert_eq!(ok(&client, &reader, "session_fading", json!({"session": lead.session})).await?, held);
    assert!(s.bound_to(&reader.subject())?.is_empty(), "naming a session made its reader a principal");
    Ok(())
}
