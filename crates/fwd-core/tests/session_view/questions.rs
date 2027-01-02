//! A question's row: one the person answered waits on them no more; how soon it wants its answer,
//! by which it stands among the others; one asked of no one stands with the triage agent of the
//! session that answers first for it; when it was last touched, its asking or its last edit; the task
//! it is about, as the row carries it and as a view that stands follows it through each of its
//! changes; and the records its text cites, named and never shown by id.

use super::ages::in_utc;
use super::relation_of_a_word::make_relation;
use super::*;
use ankurah_commons::property::Timestamp;
use ankurah_commons::records::{Created, EditedView};
use fwd_core::memories::{self, Actor, NewMemory, Occasion, Touch};
use fwd_core::ops::Amend;
use fwd_core::project::Paths;
use fwd_core::project_graph::ProjectRecord;
use fwd_core::question_priority;
use fwd_core::session_view::{Freshness, ListKind, RowAge};
use fwd_core::task_move::{self, Destination, MoveLock};
use fwd_core::working_set::Holder;

/// A question the person answered in its thread waits on them no more; one another principal
/// answered still does.
#[tokio::test]
async fn a_question_the_person_answered_waits_on_them_no_more() -> Result<()> {
    let t = two().await?;
    let mine =
        ops::post_message(&t.alpha, t.lead, "Is the retry capped?", MessagePriority::Now, asking(t.tester)).await?;
    let theirs =
        ops::post_message(&t.alpha, t.lead, "Is the backoff doubled?", MessagePriority::Now, asking(t.tester)).await?;
    let reply = |to| MessageContext { reply_to: Some(to), ..Default::default() };
    ops::post_message(&t.alpha, t.tester, "Yes, at two seconds.", MessagePriority::Next, reply(mine)).await?;
    ops::post_message(&t.alpha, t.lead, "Asking again.", MessagePriority::Next, reply(theirs)).await?;
    let json = view(&t.alpha, Reader::Identity("tester")).await?;
    let waiting: Vec<&Value> = rows(&json, "waits_on_you").into_iter().map(|r| &r["id"]).collect();
    assert_eq!(waiting, [&json!(theirs.to_base64())], "{json}");
    Ok(())
}

/// What waits on the person stands with the blockers first, then what is wanted soon, then what can
/// be answered someday, the oldest first within each, and a question whose priority is set again
/// moves to where it says: the question itself wakes a view that stands.
#[tokio::test]
async fn blockers_stand_first_and_a_question_moves_with_its_priority() -> Result<()> {
    let t = two().await?;
    let mut asked = Vec::new();
    for priority in [
        MessagePriority::Later,
        MessagePriority::Now,
        MessagePriority::Next,
        MessagePriority::Later,
        MessagePriority::Now,
    ] {
        let text = format!("Question {}?", asked.len());
        let id = ops::post_message(&t.alpha, t.lead, &text, priority, asking(t.tester)).await?;
        // Each asked a second after the one before it, as far as the questions say.
        let trx = t.alpha.begin();
        let made = 1_794_600_000_000 + 1000 * i64::try_from(asked.len())?;
        let placement: PlacementView = t.alpha.get(id).await?;
        trx.edit_part::<Created>(&placement).await?.created()?.set(&Timestamp::from_unix_millis(made))?;
        trx.commit().await?;
        asked.push(id);
    }
    let waiting = || async {
        let json = view(&t.alpha, Reader::Identity("tester")).await?;
        let said =
            |row: &&Value| (row["title"].as_str().unwrap().to_string(), row["priority"].as_str().unwrap().to_string());
        anyhow::Ok(rows(&json, "waits_on_you").iter().map(said).collect::<Vec<_>>())
    };
    let row = |n: usize, priority: &str| (format!("Question {n}?"), priority.to_string());
    assert_eq!(waiting().await?, [row(1, "now"), row(4, "now"), row(2, "next"), row(0, "later"), row(3, "later")]);

    let reads = session_view::read(&t.alpha, "s1", Reader::Identity("tester")).await?.live_reads();
    let asked_by_lead = LiveRead::QuestionsBy(t.lead);
    let mut following = Following::open(&t.alpha, reads.clone())?;
    for read in &reads {
        following.until(read, 1).await;
    }
    question_priority::set(&t.alpha, t.tester, asked[4], MessagePriority::Later).await?;
    following.until(&asked_by_lead, 2).await;
    assert_eq!(waiting().await?, [row(1, "now"), row(2, "next"), row(0, "later"), row(3, "later"), row(4, "later")]);
    Ok(())
}

/// A question the session's own agent asked of no one in particular waits on others while no triage
/// agent of the session answers first for it. Once a subagent of the session triages the project, the
/// question is asked of that agent, and stands among the active tasks alone, as its. So does one the
/// triage agent itself asks of no one, since it is the one that answers first for it. A view that
/// stands hears a question anyone else asks of no one by the triage agent's own read of them, which
/// alone tells of it.
#[tokio::test]
async fn a_question_asked_of_no_one_stands_among_the_active_tasks_of_the_sessions_own_triage_agent() -> Result<()> {
    let t = two().await?;
    let of_no_one = MessageContext { asks_project: true, ..Default::default() };
    ops::post_message(&t.alpha, t.lead, "Who reviews the retry?", MessagePriority::Next, of_no_one.clone()).await?;
    // The title of each row of the active tasks, and of what waits on others, and whose it is.
    let listed = || async {
        let json = view(&t.alpha, Reader::Identity("tester")).await?;
        let of = |kind: &str| -> Vec<Value> {
            rows(&json, kind).iter().map(|row| json!([row["title"], row["agent"]["whose"]])).collect()
        };
        anyhow::Ok((of("active_tasks"), of("waits_on_others")))
    };
    assert_eq!(listed().await?, (Vec::new(), vec![json!(["Who reviews the retry?", null])]));
    let (role, serves) = (Some(AgentRole::Triage), Some(ops::Serves::ProjectWide));
    let triage =
        ops::add_principal(&t.alpha, "triage-sam", role, serves, None, None, Some("claude-code:s1/a2")).await?;
    let its = json!(["Who reviews the retry?", "asked of triage-sam"]);
    assert_eq!(listed().await?, (vec![its.clone()], Vec::new()));
    ops::post_message(&t.alpha, triage, "Which label is right?", MessagePriority::Later, of_no_one.clone()).await?;
    assert_eq!(listed().await?, (vec![its, json!(["Which label is right?", "asked of triage-sam"])], Vec::new()));

    let project = t.alpha.projects().await?.into_iter().find(|p| p.name == "alpha").expect("alpha");
    let asked_of_no_one = LiveRead::QuestionsByName { project, handle: "triage-sam".into(), of_no_one: true };
    let reads = session_view::read(&t.alpha, "s1", Reader::Identity("tester")).await?.live_reads();
    assert!(reads.contains(&asked_of_no_one), "no read hears a question asked of no one: {reads:?}");
    let mut following = Following::open(&t.alpha, reads.clone())?;
    for read in &reads {
        following.until(read, 1).await;
    }
    ops::post_message(&t.alpha, t.tester, "Who names the page?", MessagePriority::Next, of_no_one).await?;
    assert_eq!(following.next().await, Some(asked_of_no_one), "the one read that tells of it");
    let anothers = json!(["Who names the page?", "asked of triage-sam"]);
    assert!(listed().await?.0.contains(&anothers), "it stands among the active tasks");
    Ok(())
}

/// A question's row is dated by when it was last touched, and its age is counted from then. Asked 25 active
/// hours ago and standing as it was asked, it is dated by the tag that says it was asked, is 25 active hours
/// old from that moment, and so is old. Its text edited, it is dated by `touched`, the last of its tags, at the
/// edit, and is 0 active hours old from there, and so is fresh again; and the tag that says it was asked gives
/// no time, so that the asking is not dated by the edit.
#[tokio::test]
async fn a_question_edited_since_it_was_asked_is_dated_by_the_edit_and_is_fresh_again() -> Result<()> {
    let t = two().await?;
    let question =
        ops::post_message(&t.alpha, t.lead, "Is the backoff doubled?", MessagePriority::Next, asking(t.tester)).await?;
    // Asked on 2026-11-13, as far as the question says.
    let (asked, asked_at) = (1_794_600_000_000, "2026-11-13T20:00:00Z");
    let trx = t.alpha.begin();
    let placement: PlacementView = t.alpha.get(question).await?;
    trx.edit_part::<Created>(&placement).await?.created()?.set(&Timestamp::from_unix_millis(asked))?;
    trx.commit().await?;
    for hour in 1..=25 {
        opens_an_hour(&t.alpha, "claude-code:s1/main", asked + hour * HOUR).await?;
    }
    // The tags of the question's row, each with the time it gives, and its age.
    let row = || async {
        let document = session_view::read(&t.alpha, "s1", Reader::Identity("tester")).await?.document(PAGE);
        let row = document.section(ListKind::WaitsOnYou).expect("it waits").records[0].clone();
        let tags: Vec<_> = row.tags.into_iter().map(|tag| (tag.text, tag.at)).collect();
        anyhow::Ok((tags, row.age.expect("its age")))
    };
    let (tags, age) = row().await?;
    assert_eq!(tags, [("asked".to_string(), Some(asked_at.to_string()))]);
    assert_eq!(age, RowAge { active_hours: 25, last_use: asked_at.to_string() });
    assert_eq!(Freshness::of_age(age.active_hours), Freshness::Old);

    ops::edit_message(&t.alpha, t.lead, question, "Is the backoff doubled, or capped at two seconds?").await?;
    let placement: PlacementView = t.alpha.get(question).await?;
    let edited = t.alpha.component_of::<EditedView>(&placement).await?.expect("edited").edited()?.unix_millis();
    let edited_at = in_utc(edited)?;
    let (tags, age) = row().await?;
    let touched = (session_view::TOUCHED.to_string(), Some(edited_at.clone()));
    assert_eq!(tags, [("asked".to_string(), None), touched], "the asking is not dated by the edit");
    assert_eq!(age, RowAge { active_hours: 0, last_use: edited_at });
    assert_eq!(Freshness::of_age(age.active_hours), Freshness::Fresh);
    Ok(())
}

/// A question asked about a task carries that task for its lozenge: its title and its page, and
/// that it has ended once it is finished; and its id, which the page opens it by and nothing prints. A
/// question about no task carries none.
#[tokio::test]
async fn a_question_about_a_task_carries_the_task_it_is_about() -> Result<()> {
    let t = two().await?;
    let spec = CreateTask { title: "Retry on disconnect".into(), ..Default::default() };
    let task = ops::create_task(&t.alpha, t.tester, spec).await?;
    let about = MessageContext { task_id: Some(task), ..asking(t.tester) };
    ops::post_message(&t.alpha, t.lead, "Should this task cover the page too?", MessagePriority::Now, about).await?;
    ops::post_message(&t.alpha, t.lead, "Is the backoff doubled?", MessagePriority::Next, asking(t.tester)).await?;
    let abouts = || async {
        let json = view(&t.alpha, Reader::Identity("tester")).await?;
        anyhow::Ok(rows(&json, "waits_on_you").iter().map(|row| row["about"].clone()).collect::<Vec<_>>())
    };
    let alpha = t.alpha.projects().await?.into_iter().find(|p| p.name == "alpha").expect("alpha").uuid;
    let path = format!("?p={alpha}#/tasks/{}", task.to_base64());
    assert_eq!(abouts().await?, [json!({"title": "Retry on disconnect", "tone": null, "path": path}), Value::Null]);
    let document = session_view::read(&t.alpha, "s1", Reader::Identity("tester")).await?.document(PAGE);
    let asked = document.section(ListKind::WaitsOnYou).expect("two questions wait");
    assert_eq!(asked.rows().map(|row| row.about.as_ref()?.id).collect::<Vec<_>>(), [Some(task), None]);
    ops::transition(&t.alpha, t.tester, task, Verb::Done, None).await?;
    assert_eq!(abouts().await?[0], json!({"title": "Retry on disconnect", "tone": "ended", "path": path}));
    Ok(())
}

/// The task a question is about is listened to wherever it is, so that its lozenge is drawn again
/// when the task changes, and one view that stands hears each of its changes, from the first to
/// the last. Renamed, the task changes and nothing else does: the view wakes through the task's
/// own live read, the only one that calls, and its next read names the task anew. Moved to another
/// project, the task keeps its id, and the move itself wakes the view that listened already: first
/// through the question, which goes with the task it is about, then through the task's own read,
/// at the move's last write, and the lozenge leads to that project's page. Renamed in that
/// project, and then finished there, the task wakes the same view each time, and the lozenge says
/// that it has ended.
#[tokio::test]
async fn each_change_to_the_task_a_question_is_about_wakes_a_view_that_stands_its_move_among_them() -> Result<()> {
    let t = two().await?;
    let spec = CreateTask { title: "Retry on disconnect".into(), ..Default::default() };
    let task = ops::create_task(&t.alpha, t.tester, spec).await?;
    let about = MessageContext { task_id: Some(task), ..asking(t.tester) };
    ops::post_message(&t.alpha, t.lead, "Should this task cover the page too?", MessagePriority::Now, about).await?;
    let (about_task, asked_by_lead) = (LiveRead::AboutTask(task), LiveRead::QuestionsBy(t.lead));
    // The view's live reads, opened as a follower that has just read the view opens them, each
    // past its first results: the one watcher of the test, which nothing below opens again.
    let reads = session_view::read(&t.alpha, "s1", Reader::Identity("tester")).await?.live_reads();
    assert!(reads.contains(&about_task), "the view does not listen to the task its question is about: {reads:?}");
    let mut following = Following::open(&t.alpha, reads.clone())?;
    for read in &reads {
        following.until(read, 1).await;
    }
    // The lozenge on the question's row, as the view read again shows it.
    let lozenge = || async {
        let json = view(&t.alpha, Reader::Identity("tester")).await?;
        anyhow::Ok(rows(&json, "waits_on_you")[0]["about"].clone())
    };
    let titled = |title: &str| Amend { title: Some(title.into()), ..Default::default() };
    let page_of = |project: &ProjectRecord| format!("?p={}#/tasks/{}", project.uuid, task.to_base64());
    let projects = t.alpha.projects().await?;
    let project = |name: &str| projects.iter().find(|p| p.name == name).expect("a project of the node");

    ops::amend(&t.alpha, task, titled("Retry twice")).await?;
    assert_eq!(following.next().await, Some(about_task.clone()), "the task alone changed");
    assert_eq!(lozenge().await?, json!({"title": "Retry twice", "tone": null, "path": page_of(project("alpha"))}));

    let folders = tempfile::tempdir()?;
    let paths = Paths { runtime_dir: folders.path().join("run"), data_dir: folders.path().join("data") };
    paths.ensure()?;
    let lock = MoveLock::take(&paths, || panic!("no other move holds the lock")).await?;
    let to_beta = Destination::named(&t.alpha, "beta", None).await?;
    task_move::place(&t.alpha, &[task], to_beta, lock).await?.make(&t.alpha, t.tester, None).await?;
    assert_eq!(following.next().await, Some(asked_by_lead), "the question about the task went with it, first");
    assert_eq!(following.next().await, Some(about_task.clone()), "the move reached the view that listened already");
    assert_eq!(lozenge().await?["path"], page_of(project("beta")));

    ops::amend(&t.beta, task, titled("Retry three times")).await?;
    assert_eq!(following.next().await, Some(about_task.clone()), "the task alone changed, in beta");
    ops::transition(&t.beta, t.their_tester, task, Verb::Done, None).await?;
    following.until(&about_task, 5).await;
    assert_eq!(
        lozenge().await?,
        json!({"title": "Retry three times", "tone": "ended", "path": page_of(project("beta"))})
    );
    Ok(())
}

/// A question that cites a task names it, in its title by its title and in its text as a link to
/// its page; one that cites an intention names it by its title, with no link, since the page has
/// no intention; and a reference that names nothing fwd holds is named without an id: no id shows
/// in any text of the document.
#[tokio::test]
async fn a_cited_record_is_named_and_linked_and_no_id_shows() -> Result<()> {
    let t = two().await?;
    let task = ops::create_task(
        &t.beta,
        t.their_tester,
        CreateTask { title: "Retry on disconnect".into(), ..Default::default() },
    )
    .await?;
    let text = format!(
        "Does [[{}]] cover the page too, or only the command line? I would leave the page out, since an open page draws itself again once the daemon answers.",
        task.to_base64()
    );
    ops::post_message(&t.alpha, t.lead, &text, MessagePriority::Now, asking(t.tester)).await?;
    let intention = intentions::create(&t.alpha, t.tester, "Readers keep their place", String::new(), None).await?;
    let intention = intention.0.id();
    let about = format!(
        "Is [[{}]] still what you want from the page, or has it changed? The new list opens at its top each time, which is simpler, but loses the place.",
        intention.to_base64()
    );
    ops::post_message(&t.alpha, t.lead, &about, MessagePriority::Now, asking(t.tester)).await?;
    // A reference stored before what it names was taken away, as a text written in another store
    // can hold.
    let traceless = "The project has no trace of it, and what cites it waits for what it decided.";
    let gone = EntityId::from_bytes([7; 32]);
    let trx = t.alpha.begin();
    let words = format!("Was [[{}]] ever finished, and by whom? {traceless}", gone.to_base64());
    let (placement, said, written, routing) = message::by_hand(t.alpha.project(), t.lead, 1, &words);
    let context = Json::new(json!({"to": t.tester.to_base64()}));
    let routing = MessageRouting { priority: MessagePriority::Now, context, ..routing };
    trx.create(&(placement, said, written, routing)).await?;
    trx.commit().await?;

    let json = view(&t.alpha, Reader::Identity("tester")).await?;
    let waiting = rows(&json, "waits_on_you");
    let cites = waiting
        .iter()
        .find(|r| r["title"].as_str().is_some_and(|t| t.starts_with("Does")))
        .expect("the citing question");
    assert_eq!(
        cites["title"],
        "Does Retry on disconnect cover the page too, or only the command line? I would leave the page out, since an open page…"
    );
    let beta = t.beta.projects().await?.into_iter().find(|p| p.name == "beta").expect("beta").uuid;
    assert_eq!(
        cites["lines"],
        json!([format!("Does [Retry on disconnect]({PAGE}?p={beta}#/tasks/{}) cover the page too, or only the command line? I would leave the page out, since an open page draws itself again once the daemon answers.", task.to_base64())])
    );
    let missing =
        waiting.iter().find(|r| r["title"].as_str().is_some_and(|t| t.starts_with("Was"))).expect("the other");
    assert_eq!(
        missing["title"],
        "Was something fwd cannot find ever finished, and by whom? The project has no trace of it, and what cites it waits for…"
    );
    assert_eq!(
        missing["lines"],
        json!([format!("Was something fwd cannot find ever finished, and by whom? {traceless}")])
    );
    let wanted =
        waiting.iter().find(|r| r["title"].as_str().is_some_and(|t| t.starts_with("Is"))).expect("the intention's");
    assert_eq!(
        wanted["lines"],
        json!(["Is Readers keep their place still what you want from the page, or has it changed? The new list opens at its top each time, which is simpler, but loses the place."])
    );
    for row in &waiting {
        let shown = format!("{} {}", row["title"], row["lines"]);
        let link = format!("#/tasks/{}", task.to_base64());
        let without_links = shown.replace(&link, "");
        let ids = [task, gone, intention].map(|id| id.to_base64()[..8].to_string());
        assert!(ids.iter().all(|id| !without_links.contains(id)), "{shown}");
    }
    Ok(())
}

/// A question that cites a memory names it by its title, with no link, since the page has no memory.
#[tokio::test]
async fn a_cited_memory_is_named_by_its_title() -> Result<()> {
    let t = two().await?;
    let lead = Actor::read(&t.alpha, t.lead, Holder::Principal(t.lead)).await?;
    let new = NewMemory { title: "The backoff has a cap", why: "a retry waited an hour", description: "" };
    let memory = memories::create(&t.alpha, &lead, new).await?.memory;
    // Longer than a title holds, so that the row's line gives it whole.
    let why = "The last retry waited an hour, and nothing in the settings says how long one may wait.";
    let words = format!("Do you still hold that [[{}]]? {why}", memory.0.id().to_base64());
    ops::post_message(&t.alpha, t.lead, &words, MessagePriority::Now, asking(t.tester)).await?;
    let json = view(&t.alpha, Reader::Identity("tester")).await?;
    let shown = format!("Do you still hold that The backoff has a cap? {why}");
    assert_eq!(rows(&json, "waits_on_you")[0]["lines"], json!([shown]));
    Ok(())
}

/// A question that cites a touch says that it is one of a memory, with neither an id nor a link.
#[tokio::test]
async fn a_cited_touch_is_named_as_a_touch_of_a_memory_without_an_id() -> Result<()> {
    let t = two().await?;
    let lead = Actor::read(&t.alpha, t.lead, Holder::Principal(t.lead)).await?;
    let new = NewMemory { title: "The backoff has a cap", why: "a retry waited an hour", description: "" };
    let memory = memories::create(&t.alpha, &lead, new).await?.memory;
    let occasion = Occasion { words: "the reconnect", scope: None, at: 10 };
    let touched = memories::touch(&t.alpha, &lead, std::slice::from_ref(&memory), occasion).await?;
    let [Touch::Written(touched)] = &touched[..] else { panic!("one touch: {touched:?}") };
    // Longer than a title holds, so that the row's line gives it whole.
    let why = "Its words name the reconnect alone, and the reconnect was cut from the plan before it was made.";
    let words = format!("What was [[{}]] for? {why}", touched.id().to_base64());
    ops::post_message(&t.alpha, t.lead, &words, MessagePriority::Now, asking(t.tester)).await?;
    let json = view(&t.alpha, Reader::Identity("tester")).await?;
    let said = format!("What was a touch of a memory for? {why}");
    assert_eq!(rows(&json, "waits_on_you")[0]["lines"], json!([said]));
    Ok(())
}

/// A question that cites relations names each by its kind: one of a kind this build knows, and one of a
/// kind it does not, which it names as such with the kind's word.
#[tokio::test]
async fn a_cited_relation_is_named_by_its_kind_also_where_this_build_does_not_know_it() -> Result<()> {
    let t = two().await?;
    let task = |title: &str| CreateTask { title: title.into(), ..Default::default() };
    let first = ops::create_task(&t.alpha, t.tester, task("Retry on disconnect")).await?;
    let then = ops::create_task(&t.alpha, t.tester, task("Log each retry")).await?;
    let mut cited = Vec::new();
    for word in ["depends_on", "seconded_by"] {
        let relation = make_relation(&t.alpha, t.tester, Some(word), (then, first), RelationStatus::Accepted).await?;
        cited.push(relation.to_base64());
    }
    // Longer than a title holds, so that the row's line gives it whole.
    let why = "The second was made after the first, and nothing says which of them holds.";
    let words = format!("Do you still want [[{}]] beside [[{}]]? {why}", cited[0], cited[1]);
    ops::post_message(&t.alpha, t.lead, &words, MessagePriority::Now, asking(t.tester)).await?;
    let json = view(&t.alpha, Reader::Identity("tester")).await?;
    // Markdown, whose characters a name holds are escaped.
    let words = r"Do you still want a depends on relation beside a relation of a kind this build does not know, \`seconded\_by\`?";
    assert_eq!(rows(&json, "waits_on_you")[0]["lines"], json!([format!("{words} {why}")]));
    Ok(())
}

/// A question short enough for its title to hold the whole of it still leads to what it cites: one
/// that cites a task has its text as its line, the task a link there, and its title is marked as
/// given again by that line, so that the text is read once. One that cites only an intention, which
/// has no page to lead to, has no line; nor does a task whose what only repeats its title, though it
/// cites the other task, since no line takes the place of a task's title.
#[tokio::test]
async fn a_short_question_that_cites_a_record_with_a_page_keeps_the_link_to_it() -> Result<()> {
    let t = two().await?;
    let task = t.assigned("Retry on disconnect", false, false).await?;
    let text =
        |cited: &str| format!("Does {cited} cover the page too, or only the command line? I would leave the page out.");
    let asked = text(&format!("[[{}]]", task.to_base64()));
    ops::post_message(&t.alpha, t.lead, &asked, MessagePriority::Now, asking(t.tester)).await?;
    let intention = intentions::create(&t.alpha, t.tester, "Readers keep their place", String::new(), None).await?;
    let asked = format!("Is [[{}]] still what you want?", intention.0.id().to_base64());
    ops::post_message(&t.alpha, t.lead, &asked, MessagePriority::Next, asking(t.tester)).await?;

    let title = format!("Draw the page's part of [[{}]]", task.to_base64());
    let spec = CreateTask { title: title.clone(), what: title, ..Default::default() };
    let part = ops::create_task(&t.alpha, t.tester, spec).await?;
    ops::assign(&t.alpha, t.tester, part, Some(t.lead)).await?;

    let json = view(&t.alpha, Reader::Identity("tester")).await?;
    let alpha = t.alpha.projects().await?.into_iter().find(|p| p.name == "alpha").expect("alpha").uuid;
    let link = format!("[Retry on disconnect]({PAGE}?p={alpha}#/tasks/{})", task.to_base64());
    let shown = |row: &&Value| json!([row["title"], row["title_is_cut"], row["lines"]]);
    assert_eq!(
        rows(&json, "waits_on_you").iter().map(shown).collect::<Vec<_>>(),
        [
            json!([text("Retry on disconnect"), true, [text(&link)]]),
            json!(["Is Readers keep their place still what you want?", false, []]),
        ]
    );
    let part = rows(&json, "backlog").into_iter().find(|r| r["id"] == part.to_base64()).expect("the task");
    assert_eq!(shown(&part), json!(["Draw the page's part of Retry on disconnect", false, []]));
    Ok(())
}
