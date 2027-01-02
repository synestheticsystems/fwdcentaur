//! A thread's memories and its session's ages through the tools made of `fwd memory` and `fwd session
//! fading`: each call acts and reads as the thread that makes it.

use super::*;
use fwd_core::active_hours;
use fwd_core::subject::Agent;
use std::collections::{BTreeMap, BTreeSet};

const RETRY: &str = "Reads alone are retried";
const WHY: &str = "a write sent again made two records";

/// The ids of the records of a list, in its order, each of which has one.
fn ids(list: &Value) -> Vec<&str> {
    let records = list.as_array().unwrap_or_else(|| panic!("no list: {list}")).iter();
    records.map(|record| record["id"].as_str().unwrap_or_else(|| panic!("no id: {record}"))).collect()
}

/// Of each thing that `held`, a session's, lists, by its id: whether it stands, fades or is forgotten, and its age
/// in the session's active hours.
fn ages(held: &Value) -> BTreeMap<&str, (&str, i64)> {
    let things = held["things"].as_array().unwrap_or_else(|| panic!("no things: {held}")).iter();
    things
        .map(|thing| match (thing["id"].as_str(), thing["fading"].as_str(), thing["age"]["active_hours"].as_i64()) {
            (Some(id), Some(fading), Some(age)) => (id, (fading, age)),
            _ => panic!("no thing with an age: {thing}"),
        })
        .collect()
}

/// What a thread writes down its later calls list, show and touch, and no longer list as its own once it has
/// detached it, where a thread of another session that attached it keeps it. The description is `-`, which is
/// kept as the text it is.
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

/// A session's own thread detaches for its whole session and a thread it spawned for itself alone, and each lists
/// what is its own, or with `session` what is its session's.
#[tokio::test(flavor = "multi_thread")]
async fn a_sessions_own_thread_detaches_for_the_whole_session_and_a_spawned_one_for_itself() -> Result<()> {
    let s = Scratch::new()?;
    let client = s.client().await?;
    let lead = Thread::top("019f2d3a-0000-7000-8000-0000000000f8");
    let spawned = Thread::spawned("019f2d3a-0000-7000-8000-0000000000f9", &lead);
    let leads = made(&ok(&client, &lead, "memory_create", json!({"title": RETRY, "why": WHY})).await?);
    let args = json!({"title": "The cap is read once, at the start", "why": "it was changed and nothing came of it"});
    let spawneds = made(&ok(&client, &spawned, "memory_create", args).await?);
    ok(&client, &spawned, "memory_attach", json!({"ids": [leads]})).await?;
    let principal = |t: &Thread| {
        let bound = s.bound_to(&t.subject())?;
        Ok::<_, anyhow::Error>(bound[0]["id"].as_str().ok_or_else(|| anyhow!("no id in {bound:?}"))?.to_string())
    };
    let (lead_id, spawned_id) = (principal(&lead)?, principal(&spawned)?);

    let listed = async |t: &Thread, args: Value| {
        let list = ok(&client, t, "memory_list", args).await?;
        Ok::<_, anyhow::Error>(BTreeSet::from_iter(ids(&list).into_iter().map(str::to_string)))
    };
    let detached_from = async |t: &Thread, id: &str| {
        let detached = ok(&client, t, "memory_detach", json!({"reason": "It was fixed", "ids": [id]})).await?;
        Ok::<_, anyhow::Error>(BTreeSet::from_iter(ids(&detached[0]["detached_from"]).into_iter().map(str::to_string)))
    };
    let both = BTreeSet::from([leads.clone(), spawneds.clone()]);
    let (only_leads, only_spawneds) = (BTreeSet::from([leads.clone()]), BTreeSet::from([spawneds.clone()]));
    assert_eq!(listed(&lead, json!({})).await?, only_leads);
    assert_eq!(listed(&lead, json!({"session": true})).await?, both);

    assert_eq!(detached_from(&spawned, &leads).await?, BTreeSet::from([spawned_id.clone()]));
    assert_eq!(listed(&spawned, json!({})).await?, only_spawneds);
    assert_eq!(listed(&lead, json!({})).await?, only_leads, "the session's own thread keeps it");

    ok(&client, &spawned, "memory_attach", json!({"ids": [leads]})).await?;
    assert_eq!(detached_from(&lead, &leads).await?, BTreeSet::from([lead_id, spawned_id.clone()]));
    assert_eq!(detached_from(&lead, &spawneds).await?, BTreeSet::from([spawned_id]), "one the lead never had");
    assert_eq!(listed(&spawned, json!({"session": true})).await?, BTreeSet::new());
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

/// What each of the tools answers a thread that no principal is bound to, and what the same command does in that
/// thread's shell. A call that acts as the thread makes its principal, where the shell makes none and refuses the
/// command until the thread has named itself. A read of anything else answers alike at both, and makes none.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_nobody_is_bound_to_is_named_by_its_tools_and_told_to_name_itself_in_its_shell() -> Result<()> {
    early_in_an_hour();
    let s = Scratch::new()?;
    let client = s.client().await?;
    let writer = Thread::top("019f2d3a-0000-7000-8000-0000000000fb");
    let id = made(&ok(&client, &writer, "memory_create", json!({"title": RETRY, "why": WHY})).await?);
    let (id, session) = (id.as_str(), writer.session.as_str());
    let new = json!({"title": "The cap is read once, at the start", "why": WHY});
    let of_its_own: [(&str, Value, &[&str]); 7] = [
        ("memory_create", new, &["memory", "create", "A late ack is dropped", "--why", WHY]),
        ("memory_list", json!({}), &["memory", "list"]),
        ("memory_list", json!({"session": true}), &["memory", "list", "--session"]),
        ("memory_attach", json!({"ids": [id]}), &["memory", "attach", id]),
        ("memory_touch", json!({"for": "a test", "ids": [id]}), &["memory", "touch", "--for", "a test", id]),
        ("memory_detach", json!({"reason": "Fixed", "ids": [id]}), &["memory", "detach", "--reason", "Fixed", id]),
        ("session_fading", json!({}), &["session", "fading"]),
    ];
    let of_others: [(&str, Value, &[&str]); 3] = [
        ("memory_list", json!({"all": true}), &["memory", "list", "--all"]),
        ("memory_show", json!({"id": id}), &["memory", "show", id]),
        ("session_fading", json!({"session": session}), &["session", "fading", session]),
    ];
    // Each by a thread of its own, its shell before its tool.
    let mut number = 0;
    let mut thread = || {
        number += 1;
        Thread::top(&format!("019f2d3a-0000-7000-8000-0000000d{number:04}"))
    };
    let typed = |t: &Thread, command: &[&str]| {
        let shell = [("CODEX_SESSION_ID", t.session.as_str()), ("CODEX_THREAD_ID", t.thread.as_str())];
        s.output_with(&[&["--format", "json"][..], command].concat(), &shell)
    };
    for (tool, arguments, command) in of_its_own {
        let t = thread();
        let refused = typed(&t, command)?.expect_err("the shell names nobody");
        assert!(refused.contains("has not named itself") && refused.contains("fwd principal add"), "{refused}");
        assert!(s.bound_to(&t.subject())?.is_empty(), "{command:?} made a principal");
        let answer = call(&client, Some(t.meta()), tool, arguments.clone()).await?;
        // It has nothing to detach, and is told so as the principal that the call made it.
        let error = answer.structured_content.unwrap_or_default()["error"].clone();
        let detaches = tool == "memory_detach";
        assert_eq!(error.as_str().is_some_and(|why| why.contains("nothing was detached")), detaches, "{tool}: {error}");
        assert_eq!(answer.is_error == Some(true), detaches, "{tool} {arguments}: {error}");
        assert_eq!(s.bound_to(&t.subject())?.len(), 1, "{tool} {arguments}");
    }
    for (tool, arguments, command) in of_others {
        let t = thread();
        let answer = ok(&client, &t, tool, arguments.clone()).await?;
        let typed = typed(&t, command)?.map_err(|why| anyhow!("{command:?} was refused: {why}"))?;
        assert_eq!(serde_json::from_str::<Value>(&typed)?, answer, "{tool} {arguments}");
        assert!(s.bound_to(&t.subject())?.is_empty(), "{tool} {arguments} made a principal");
    }
    Ok(())
}

/// What a session's threads hold between them, each thing with its age, which grows with the session's active
/// hours: read by either thread as its own session's, and by a thread of another session that names it, which is
/// made no principal. A thing of another session is not in it, and is in what that one's name gives.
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
    let other = Thread::top("019f2d3a-0000-7000-8000-0000000000fa");
    let others = json!({"title": "The cap is read once, at the start", "why": WHY});
    let others = made(&ok(&client, &other, "memory_create", others).await?);
    let held = ok(&client, &lead, "session_fading", json!({})).await?;
    assert_eq!(ages(&held), BTreeMap::from([(memory.as_str(), ("stands", 0)), (&task, ("stands", 0))]));

    // The session is at work in five hours more, past the last at which a task worked on stands.
    let (project, paths) = s.project()?;
    let joined = daemon::ensure_daemon(&paths, &project, Autostart::Never).await?;
    let agent = Agent::read(&lead.subject()).expect("an agent's subject");
    for hour in 1..=5 {
        active_hours::open(&joined.graph, agent.session(), fwd_core::now_ms() + hour * 3_600_000).await?;
    }
    let held = ok(&client, &lead, "session_fading", json!({})).await?;
    assert_eq!(ages(&held), BTreeMap::from([(memory.as_str(), ("stands", 5)), (&task, ("fades", 5))]));
    assert_eq!(ok(&client, &spawned, "session_fading", json!({})).await?, held);

    let reader = Thread::top("019f2d3a-0000-7000-8000-0000000000f7");
    assert_eq!(ok(&client, &reader, "session_fading", json!({"session": lead.session})).await?, held);
    let of_other = ok(&client, &reader, "session_fading", json!({"session": other.session})).await?;
    assert_eq!(of_other["session"], json!(format!("codex:{}", other.session)));
    assert_eq!(ages(&of_other), BTreeMap::from([(others.as_str(), ("stands", 0))]));
    assert!(s.bound_to(&reader.subject())?.is_empty(), "naming a session made its reader a principal");
    Ok(())
}
