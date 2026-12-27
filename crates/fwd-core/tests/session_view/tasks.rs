//! An agent's tasks in the view: the section each stands in by its status, whose work the
//! active tasks show while a subagent's task is on hold, and what an agent that retired left on hold.

use super::*;

/// The tasks assigned to an agent stand in three sections, by the status of each (D287, "Active
/// Tasks lists only what is being worked on now; what is next up for the session is its backlog,
/// shown as a count"; D281, "A task on hold has the status on hold: it is in progress nowhere"): one
/// it started, and one it submitted for review, among its active tasks; one it has yet to start, and
/// one only proposed, in its backlog; and one it put on hold on hold, with the reason, until a
/// release puts it in the backlog, and a start among the active tasks.
#[tokio::test]
async fn an_agents_tasks_stand_among_its_active_tasks_in_its_backlog_or_on_hold() -> Result<()> {
    let t = two().await?;
    let (started, submitted, parked) = (
        t.assigned("Retry on disconnect", false, false).await?,
        t.assigned("Cap the backoff", false, true).await?,
        t.assigned("Draw the panel", false, false).await?,
    );
    t.assigned("Log each retry", false, false).await?;
    t.assigned("Name the page", true, false).await?;
    for task in [started, submitted, parked] {
        ops::start(&t.alpha, t.lead, task, None).await?;
    }
    ops::transition(&t.alpha, t.lead, submitted, Verb::Submit, Some("commit 61d5e13, its tests")).await?;
    let reason = "waits for the merge of pull request 12";
    ops::hold(&t.alpha, t.lead, parked, reason).await?;

    // Each section of tasks: its rows' titles, each with its first tag, which says its status, or
    // under On Hold with the reason of its hold.
    let sections = || async {
        let json = view(&t.alpha, Reader::Identity("tester")).await?;
        let listed = |section: &str| -> Vec<(String, String)> {
            let said = |row: &&Value| {
                let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
                let beside = if section == "on_hold" { &row["hold_reason"] } else { &row["tags"][0]["text"] };
                (text(&row["title"]), text(beside))
            };
            rows(&json, section).iter().map(said).collect()
        };
        anyhow::Ok((listed("active_tasks"), listed("backlog"), listed("on_hold")))
    };
    let pair = |title: &str, said: &str| (title.to_string(), said.to_string());
    let (active, backlog, on_hold) = sections().await?;
    assert_eq!(active, [pair("Retry on disconnect", "in progress"), pair("Cap the backoff", "in review")]);
    assert_eq!(backlog, [pair("Log each retry", "open"), pair("Name the page", "proposed")]);
    assert_eq!(on_hold, [pair("Draw the panel", reason)]);

    ops::release(&t.alpha, parked).await?;
    let (active, backlog, on_hold) = sections().await?;
    assert_eq!((active.len(), on_hold.len()), (2, 0), "released, it is next up: {active:?}");
    assert!(backlog.contains(&pair("Draw the panel", "open")), "{backlog:?}");
    ops::start(&t.alpha, t.lead, parked, None).await?;
    let (active, ..) = sections().await?;
    assert!(active.contains(&pair("Draw the panel", "in progress")), "started, it is worked on again: {active:?}");
    Ok(())
}

/// The active tasks are divided by agent while the session's own agent and its subagent both work
/// on one, and only then; and a task on hold is in progress nowhere (D281, "A task on hold has the
/// status on hold: it is in progress nowhere"): the subagent's one task put on hold, the section is
/// one list of the own agent's, whose rows name no one, and the task stands on hold under the
/// subagent's name; started again, the two agents have each their own again.
#[tokio::test]
async fn a_subagents_task_on_hold_is_no_work_the_active_tasks_are_divided_by() -> Result<()> {
    let t = two().await?;
    let own = t.assigned("Retry on disconnect", false, false).await?;
    ops::start(&t.alpha, t.lead, own, None).await?;
    let theirs = CreateTask { title: "Draw the panel".into(), ..Default::default() };
    let theirs = ops::create_task(&t.alpha, t.tester, theirs).await?;
    ops::start(&t.alpha, t.subagent, theirs, None).await?;
    // The active tasks: the agents they are divided by, each with its rows' titles, and the rows of
    // the section itself, each with the agent it names; then the rows on hold, the same.
    let shown = || async {
        let json = view(&t.alpha, Reader::Identity("tester")).await?;
        let named = |rows: &Value| -> Vec<Value> {
            rows.as_array().into_iter().flatten().map(|r| json!([r["title"], r["agent"]["name"]])).collect()
        };
        let active = section(&json, "active_tasks");
        let agents: Vec<Value> = (active["agents"].as_array().into_iter().flatten())
            .map(|agent| json!([agent["title"], named(&agent["records"])]))
            .collect();
        anyhow::Ok(json!([agents, named(&active["records"]), named(&section(&json, "on_hold")["records"])]))
    };
    let both =
        json!([[["lead-sam", [["Retry on disconnect", null]]], ["impl-sam", [["Draw the panel", null]]]], [], []]);
    assert_eq!(shown().await?, both);
    ops::hold(&t.alpha, t.subagent, theirs, "waits for the merge of pull request 12").await?;
    assert_eq!(shown().await?, json!([[], [["Retry on disconnect", null]], [["Draw the panel", "impl-sam"]]]));
    ops::start(&t.alpha, t.subagent, theirs, None).await?;
    assert_eq!(shown().await?, both);
    Ok(())
}

/// A task an agent left on hold when its job ended stays in the session's view until someone
/// finishes it (D284, "The session view is the agent's status panel: Active Tasks, On Hold, and
/// under Waiting On You what its agents actually wait on the person for"). An implementer puts its
/// task on hold for a merge and retires: the view keeps the task under On Hold, with its reason and
/// the implementer's name, and nothing else of the implementer's, not the task it left in progress,
/// the one it had yet to start or the question it asked. The view listens to the tasks of the
/// session's retired principals as one read, and to no working set of theirs: the lead marking the
/// task done wakes it, and the section is gone; and a hold put on the task left in progress brings
/// that task into it.
#[tokio::test]
async fn a_task_a_retired_agent_left_on_hold_stays_in_the_view_until_it_is_finished() -> Result<()> {
    let t = two().await?;
    // A task the person files and assigns to the implementer.
    let (alpha, tester, subagent) = (&t.alpha, t.tester, t.subagent);
    let task = |title: &'static str| async move {
        let made = ops::create_task(alpha, tester, CreateTask { title: title.into(), ..Default::default() }).await?;
        ops::assign(alpha, tester, made, Some(subagent)).await?;
        anyhow::Ok(made)
    };
    let (parked, under_way) = (task("Draw the panel").await?, task("Retry on disconnect").await?);
    task("Log each retry").await?;
    for started in [parked, under_way] {
        ops::start(&t.alpha, t.subagent, started, None).await?;
    }
    let waits = "waits for the merge of pull request 12";
    ops::hold(&t.alpha, t.subagent, parked, waits).await?;
    ops::post_message(&t.alpha, t.subagent, "Is the backoff doubled?", MessagePriority::Next, asking(t.tester)).await?;
    ops::retire_principal(&t.alpha, "impl-sam").await?;

    // The kinds of the view's sections, less the active intentions, and the rows on hold.
    let shown = || async {
        let json = view(&t.alpha, Reader::Identity("tester")).await?;
        let kinds: Vec<Value> =
            json["sections"].as_array().into_iter().flatten().skip(1).map(|s| s["section"].clone()).collect();
        anyhow::Ok((kinds, rows(&json, "on_hold").into_iter().cloned().collect::<Vec<_>>()))
    };
    let (kinds, on_hold) = shown().await?;
    assert_eq!(kinds, ["on_hold"], "nothing else of a retired principal's is shown");
    let [row] = &on_hold[..] else { panic!("the one task it left on hold: {on_hold:?}") };
    assert_eq!((&row["title"], &row["hold_reason"]), (&json!("Draw the panel"), &json!(waits)));
    assert_eq!((&row["agent"]["name"], &row["lines"]), (&json!("impl-sam"), &json!([format!("On hold: {waits}")])));

    let reads = session_view::read(&t.alpha, "s1", Reader::Identity("tester")).await?.live_reads();
    let left_tasks = LiveRead::TasksAssignedToAny(BTreeSet::from([t.subagent]));
    assert!(reads.contains(&left_tasks), "the view does not listen to its retired principals' tasks: {reads:?}");
    assert!(
        !reads.contains(&LiveRead::TasksAssignedTo(t.subagent)) && !reads.contains(&LiveRead::QuestionsBy(t.subagent))
    );
    let mut following = Following::open(&t.alpha, reads.clone())?;
    for read in &reads {
        following.until(read, 1).await;
    }
    ops::transition(&t.alpha, t.lead, parked, Verb::Done, None).await?;
    assert_eq!(following.next().await, Some(left_tasks.clone()), "the task alone changed");
    assert_eq!(shown().await?.0, [] as [&str; 0], "finished, it is gone, and the section with it");

    ops::hold(&t.alpha, t.lead, under_way, "waits for an agent to take it up").await?;
    assert_eq!(following.next().await, Some(left_tasks), "the task alone changed");
    let on_hold = shown().await?.1;
    assert_eq!(on_hold.iter().map(|row| &row["title"]).collect::<Vec<_>>(), [&json!("Retry on disconnect")]);
    Ok(())
}
