//! A question's row: one the person answered waits on them no more; how soon it wants its answer,
//! by which it stands among the others; when it was last touched, its asking or its last edit; the
//! task it is about, as the row carries it and as a view that stands follows it through each of its
//! changes; and the records its text cites, named and never shown by id.

use super::relation_of_a_word::relation_of;
use super::*;
use ankurah_commons::property::Timestamp;
use ankurah_commons::records::{Created, EditedView};
use fwd_core::ops::Amend;
use fwd_core::project::Paths;
use fwd_core::project_graph::ProjectRecord;
use fwd_core::question_priority;
use fwd_core::session_view::Freshness;
use fwd_core::task_move::{self, Destination, MoveLock};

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
    let waiting: Vec<&Value> = rows(&json, 0, "waits_on_you").into_iter().map(|r| &r["id"]).collect();
    assert_eq!(waiting, [&json!(theirs.to_base64())], "{json}");
    Ok(())
}

/// What waits on the person stands with the blockers first, then what is wanted soon, then what can
/// be answered someday, the newest first within each, and a question whose priority is set again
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
        anyhow::Ok(rows(&json, 0, "waits_on_you").iter().map(said).collect::<Vec<_>>())
    };
    let row = |n: usize, priority: &str| (format!("Question {n}?"), priority.to_string());
    assert_eq!(waiting().await?, [row(4, "now"), row(1, "now"), row(2, "next"), row(3, "later"), row(0, "later")]);

    let reads = session_view::read(&t.alpha, "s1", Reader::Identity("tester")).await?.live_reads();
    let asked_by_lead = LiveRead::QuestionsBy(t.lead);
    let mut following = Following::open(&t.alpha, reads.clone())?;
    for read in &reads {
        following.until(read, 1).await;
    }
    question_priority::set(&t.alpha, t.tester, asked[4], MessagePriority::Later).await?;
    following.until(&asked_by_lead, 2).await;
    assert_eq!(waiting().await?, [row(1, "now"), row(2, "next"), row(4, "later"), row(3, "later"), row(0, "later")]);
    Ok(())
}

/// A question's row is dated by when it was last touched, and is as fresh as that makes it. Asked
/// long ago and standing as it was asked, it is dated by the tag that says it was asked, and is
/// old. Its text edited, it is dated by `touched`, the last of its tags, at the edit, and is fresh
/// again, and the tag that says it was asked gives no time, so that the asking is not dated by the
/// edit.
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
    // The tags of the question's row, each with the time it gives.
    let tags = || async {
        let json = view(&t.alpha, Reader::Identity("tester")).await?;
        let tags = rows(&json, 0, "waits_on_you")[0]["tags"].as_array().cloned().unwrap_or_default();
        let dated = |tag: &Value| (tag["text"].as_str().map(str::to_string), tag["at"].as_str().map(str::to_string));
        anyhow::Ok(tags.iter().map(dated).collect::<Vec<_>>())
    };
    assert_eq!(tags().await?, [(Some("asked".to_string()), Some(asked_at.to_string()))]);
    assert_eq!(Freshness::since(asked), Freshness::Old);

    ops::edit_message(&t.alpha, t.lead, question, "Is the backoff doubled, or capped at two seconds?").await?;
    let edited = t.alpha.component_of::<EditedView>(&placement).await?.expect("an edit says when it was made");
    let edited = edited.edited()?.unix_millis();
    let [asking, touched] = &tags().await?[..] else {
        panic!("the tag that says it was asked, then when it was touched")
    };
    assert_eq!(asking, &(Some("asked".to_string()), None), "the asking is not dated by the edit");
    assert_eq!(touched.0.as_deref(), Some(session_view::TOUCHED));
    assert!(touched.1.as_deref() > Some(asked_at), "its edit, after its asking: {touched:?}");
    assert_eq!(Freshness::since(edited), Freshness::Fresh);
    Ok(())
}

/// A question asked about a task carries that task for its lozenge: its title and its page, and
/// that it has ended once it is finished. A question about no task carries none.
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
        anyhow::Ok(rows(&json, 0, "waits_on_you").iter().map(|row| row["about"].clone()).collect::<Vec<_>>())
    };
    let alpha = t.alpha.projects().await?.into_iter().find(|p| p.name == "alpha").expect("alpha").uuid;
    let path = format!("?p={alpha}#/tasks/{}", task.to_base64());
    assert_eq!(abouts().await?, [json!({"title": "Retry on disconnect", "tone": null, "path": path}), Value::Null]);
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
        anyhow::Ok(rows(&json, 0, "waits_on_you")[0]["about"].clone())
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
        "Does [[{}]] cover the page too, or only the command line? I would leave the page out.",
        task.to_base64()
    );
    ops::post_message(&t.alpha, t.lead, &text, MessagePriority::Now, asking(t.tester)).await?;
    let intention = intentions::create(&t.alpha, t.tester, "Readers keep their place", String::new(), None).await?;
    let intention = intention.0.id();
    let about = format!("Is [[{}]] still what you want from the page, or has it changed?", intention.to_base64());
    ops::post_message(&t.alpha, t.lead, &about, MessagePriority::Now, asking(t.tester)).await?;
    // A reference stored before what it names was taken away, as a text written in another store
    // can hold.
    let gone = EntityId::from_bytes([7; 32]);
    let trx = t.alpha.begin();
    let words = format!("Was [[{}]] ever finished, and by whom?", gone.to_base64());
    let (placement, said, written, routing) = message::by_hand(t.alpha.project(), t.lead, 1, &words);
    let context = Json::new(json!({"to": t.tester.to_base64()}));
    let routing = MessageRouting { priority: MessagePriority::Now, context, ..routing };
    trx.create(&(placement, said, written, routing)).await?;
    trx.commit().await?;

    let json = view(&t.alpha, Reader::Identity("tester")).await?;
    let waiting = rows(&json, 0, "waits_on_you");
    let cites = waiting
        .iter()
        .find(|r| r["title"].as_str().is_some_and(|t| t.starts_with("Does")))
        .expect("the citing question");
    assert_eq!(cites["title"], "Does Retry on disconnect cover the page too,…");
    let beta = t.beta.projects().await?.into_iter().find(|p| p.name == "beta").expect("beta").uuid;
    assert_eq!(
        cites["lines"],
        json!([format!("Does [Retry on disconnect]({PAGE}?p={beta}#/tasks/{}) cover the page too, or only the command line? I would leave the page out.", task.to_base64())])
    );
    let missing =
        waiting.iter().find(|r| r["title"].as_str().is_some_and(|t| t.starts_with("Was"))).expect("the other");
    assert_eq!(missing["title"], "Was something fwd cannot find ever finished, and…");
    assert_eq!(missing["lines"], json!(["Was something fwd cannot find ever finished, and by whom?"]));
    let wanted =
        waiting.iter().find(|r| r["title"].as_str().is_some_and(|t| t.starts_with("Is"))).expect("the intention's");
    assert_eq!(
        wanted["lines"],
        json!(["Is Readers keep their place still what you want from the page, or has it changed?"])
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

/// A question that cites relations names each by its kind: one of a kind this build knows, and one of a
/// kind it does not, which it names as such with the kind's word.
#[tokio::test]
async fn a_cited_relation_is_named_by_its_kind_also_where_this_build_does_not_know_it() -> Result<()> {
    let t = two().await?;
    let task = |title: &str| CreateTask { title: title.into(), ..Default::default() };
    let first = ops::create_task(&t.alpha, t.tester, task("Retry on disconnect")).await?;
    let then = ops::create_task(&t.alpha, t.tester, task("Log each retry")).await?;
    let trx = t.alpha.begin();
    let mut cited = Vec::new();
    for word in ["depends_on", "seconded_by"] {
        let relation = relation_of(t.alpha.project(), t.tester, Some(word), (then, first));
        cited.push(trx.create(&relation).await?.id().to_base64());
    }
    trx.commit().await?;
    let words = format!("Do you still want [[{}]] beside [[{}]]?", cited[0], cited[1]);
    ops::post_message(&t.alpha, t.lead, &words, MessagePriority::Now, asking(t.tester)).await?;
    let json = view(&t.alpha, Reader::Identity("tester")).await?;
    // Markdown, whose characters a name holds are escaped.
    let words = r"Do you still want a depends on relation beside a relation of a kind this build does not know, \`seconded\_by\`?";
    assert_eq!(rows(&json, 0, "waits_on_you")[0]["lines"], json!([words]));
    Ok(())
}
