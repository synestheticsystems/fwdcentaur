//! Reading the person's view of a session from a node (`session_view::read`), over two projects of
//! one store in memory: whose groups it holds and in what order whichever project it is read
//! through, the person it is for resolved once and strictly in each project, the questions they
//! answered, when a question was last touched, which of an agent's sections each of its tasks
//! stands in, what a subagent is doing while a task of its is on hold, what an agent that retired
//! left on hold, the task a question is about, followed where it alone changes, the records a text
//! cites named, never shown by id, and the session's active intentions, with when each was last
//! touched and what the view's live reads follow of whose words each holds, and the view of a
//! conversation no command has recorded, followed on a store too large to read whole, and of a
//! recorded one, followed through the undoing of its record. How a read becomes a document is
//! tested beside it (src/session_view/tests.rs).

use ankurah::property::{Json, Ref};
use ankurah::{policy::DEFAULT_CONTEXT, Context, EntityId};
use ankurah_commons::records::{Attribution, ClosedView, EditedView};
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;
use fwd_core::decision_log::date;
use fwd_core::durable;
use fwd_core::intentions;
use fwd_core::live_read::{Listening, LiveRead};
use fwd_core::model::*;
use fwd_core::ops::{self, Amend, CreateTask, MessageContext};
use fwd_core::project::Paths;
use fwd_core::project_graph::{ProjectGraph, ProjectRecord};
use fwd_core::rules::Verb;
use fwd_core::session_key::{self, AppRecord};
use fwd_core::session_view::{self, Document, Freshness, Held, Reader};
use fwd_core::task_move::{self, Destination, MoveLock};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;

mod common;

const PAGE: &str = "http://127.0.0.1:4242/";

/// alpha and beta over one store in memory, each with its person `tester`; the session `s1`'s own
/// thread is `lead-sam` in both, and its subagent `a1` is `impl-sam` in alpha.
struct Two {
    /// The node's context, through which a test writes what fwd's own writes never make.
    node: Context,
    alpha: ProjectGraph,
    beta: ProjectGraph,
    tester: EntityId,
    their_tester: EntityId,
    lead: EntityId,
    their_lead: EntityId,
    subagent: EntityId,
}

async fn two() -> Result<Two> {
    two_over(SqliteStorageEngine::open_in_memory().await?).await
}

/// [`two`] over `store`.
async fn two_over(store: SqliteStorageEngine) -> Result<Two> {
    let node = durable::open(store).await?;
    let ctx = node.context_async(DEFAULT_CONTEXT).await?;
    let alpha = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "alpha").await?;
    let beta = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "beta").await?;
    let tester = ops::ensure_principal(&alpha, "tester", "tester", PrincipalKind::Human, None).await?;
    let their_tester = ops::ensure_principal(&beta, "tester", "tester", PrincipalKind::Human, None).await?;
    let agent = |graph: &ProjectGraph, name: &'static str, subject: &'static str| {
        let graph = graph.clone();
        async move { ops::add_principal(&graph, name, Some(AgentRole::Lead), None, None, None, Some(subject)).await }
    };
    // In beta first, so that a read that kept the order things were made in would put beta first.
    let their_lead = agent(&beta, "lead-sam", "claude-code:s1/main").await?;
    let lead = agent(&alpha, "lead-sam", "claude-code:s1/main").await?;
    let subagent = ops::add_principal(
        &alpha,
        "impl-sam",
        Some(AgentRole::Implementer),
        None,
        None,
        None,
        Some("claude-code:s1/a1"),
    )
    .await?;
    Ok(Two { node: ctx, alpha, beta, tester, their_tester, lead, their_lead, subagent })
}

impl Two {
    /// A task of alpha titled `title` that the person files, proposed or open, needing review or
    /// not, and assigns to the lead.
    async fn assigned(&self, title: &str, propose: bool, needs_review: bool) -> Result<EntityId> {
        let spec = CreateTask { title: title.into(), propose, needs_review, ..Default::default() };
        let task = ops::create_task(&self.alpha, self.tester, spec).await?;
        ops::assign(&self.alpha, self.tester, task, Some(self.lead)).await?;
        Ok(task)
    }
}

/// The view of `s1` for `reader`, read through `graph`, as JSON.
async fn view(graph: &ProjectGraph, reader: Reader<'_>) -> Result<Value> {
    let document: Document = session_view::read(graph, "s1", reader).await?.document(PAGE);
    Ok(serde_json::to_value(document)?)
}

fn asking(to: EntityId) -> MessageContext {
    MessageContext { to: Some(to.to_base64()), ..Default::default() }
}

/// The tags of `row` less the one that says when it was last touched, which is the last of them
/// and the only one with a time.
fn tags_but_touched(row: &Value) -> Value {
    let mut tags = row["tags"].as_array().cloned().unwrap_or_default();
    let touched = tags.pop().unwrap_or(Value::Null);
    assert!(touched["text"] == session_view::TOUCHED && touched["at"].is_string(), "{row}");
    assert!(tags.iter().all(|tag| tag["at"].is_null()), "{row}");
    json!(tags)
}

/// The rows of the list `section` of the group `g`.
fn rows<'a>(json: &'a Value, g: usize, section: &str) -> Vec<&'a Value> {
    json["principals"][g]["sections"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|s| s["section"] == section)
        .flat_map(|s| s["records"].as_array().into_iter().flatten())
        .collect()
}

/// The session's own thread's groups come first, by project name, then its subagent's, whichever
/// project the view is read through.
#[tokio::test]
async fn the_groups_stand_in_one_order_whichever_project_the_view_is_read_through() -> Result<()> {
    let t = two().await?;
    for graph in [&t.beta, &t.alpha] {
        let json = view(graph, Reader::Identity("tester")).await?;
        let groups: Vec<String> = json["principals"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|g| format!("{} {}", g["title"].as_str().unwrap_or(""), g["tags"][1]["text"].as_str().unwrap_or("")))
            .collect();
        assert_eq!(groups, ["lead-sam alpha", "lead-sam beta", "impl-sam alpha"], "{json}");
    }
    Ok(())
}

/// The person is the one person of their name in each project: what is asked of them there waits
/// on them, and its Answer acts as that principal, by its id. Where two people share the name, what
/// is asked of either is not counted as theirs and the document says so; a name only an agent
/// has, or an id that names an agent, is said on the document and offers nothing to answer; an id,
/// or its start, that names a person reads as their name does.
#[tokio::test]
async fn the_person_is_resolved_once_and_strictly_in_each_project() -> Result<()> {
    let t = two().await?;
    let in_alpha =
        ops::post_message(&t.alpha, t.lead, "Should the primer name the page?", Priority::Now, asking(t.tester))
            .await?;
    // A second person named tester in beta, which the commands would never make, but a store can hold.
    let trx = t.beta.begin();
    let twin = trx
        .create(&Principal {
            project: t.beta.project(),
            kind: PrincipalKind::Human,
            handle: "tester".into(),
            display_name: "tester".into(),
            auth_subject: None,
            agent_role: None,
            active: true,
            member: Some(true),
            subject: None,
            succeeded_by: None,
            serves: None,
            last_active: None,
        })
        .await?
        .id();
    trx.commit().await?;
    let beta_lead =
        ops::principals(&t.beta).await?.into_iter().find(|p| p.handle().ok().as_deref() == Some("lead-sam"));
    let beta_lead = beta_lead.map(|p| p.id()).expect("lead-sam in beta");
    ops::post_message(&t.beta, beta_lead, "Which of you is it?", Priority::Now, asking(t.their_tester)).await?;

    let json = view(&t.alpha, Reader::Identity("tester")).await?;
    let waiting = rows(&json, 0, "waits_on_you");
    assert_eq!(waiting.len(), 1, "{json}");
    assert_eq!(waiting[0]["id"], in_alpha.to_base64());
    assert_eq!(waiting[0]["actions"][0]["args"][3], t.tester.to_base64());
    let others = rows(&json, 1, "waits_on_others");
    assert_eq!(others.len(), 1, "a question to one of two people named tester is no one's here: {json}");
    assert_eq!(
        json["lines"],
        json!(["More than one person is named tester in beta: what they are asked there is not counted as waiting on you, and none of it can be answered here."])
    );
    assert!(twin != t.their_tester);

    let by_id = view(&t.alpha, Reader::Named(&t.tester.to_base64()[..8])).await?;
    assert_eq!(by_id["principals"], json["principals"], "an id's start names the same person");

    let agent = view(&t.alpha, Reader::Named("impl-sam")).await?;
    assert_eq!(
        agent["lines"],
        json!(["impl-sam names an agent, and the view is a person's, so nothing here waits on you and nothing can be answered."])
    );
    assert!(rows(&agent, 0, "waits_on_you").is_empty());
    let agent_id = view(&t.alpha, Reader::Named(&t.lead.to_base64())).await?;
    assert_eq!(
        agent_id["lines"],
        json!(["`--as` names an agent, and the view is a person's, so nothing here waits on you and nothing can be answered."])
    );
    let nobody = view(&t.alpha, Reader::Identity("nobody")).await?;
    assert_eq!(
        nobody["lines"],
        json!(["no person is named nobody in any project fwd holds, so nothing here waits on you and nothing can be answered."])
    );
    Ok(())
}

/// A question the person answered in its thread waits on them no more; one another principal
/// answered still does.
#[tokio::test]
async fn a_question_the_person_answered_waits_on_them_no_more() -> Result<()> {
    let t = two().await?;
    let mine = ops::post_message(&t.alpha, t.lead, "Is the retry capped?", Priority::Now, asking(t.tester)).await?;
    let theirs =
        ops::post_message(&t.alpha, t.lead, "Is the backoff doubled?", Priority::Now, asking(t.tester)).await?;
    let reply = |to| MessageContext { reply_to: Some(to), ..Default::default() };
    ops::post_message(&t.alpha, t.tester, "Yes, at two seconds.", Priority::Next, reply(mine)).await?;
    ops::post_message(&t.alpha, t.lead, "Asking again.", Priority::Next, reply(theirs)).await?;
    let json = view(&t.alpha, Reader::Identity("tester")).await?;
    let waiting: Vec<&Value> = rows(&json, 0, "waits_on_you").into_iter().map(|r| &r["id"]).collect();
    assert_eq!(waiting, [&json!(theirs.to_base64())], "{json}");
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
        ops::post_message(&t.alpha, t.lead, "Is the backoff doubled?", Priority::Next, asking(t.tester)).await?;
    // Asked on 2026-11-13, as far as the question says.
    let (asked, asked_at) = (1_794_600_000_000, "2026-11-13T20:00:00Z");
    let trx = t.alpha.begin();
    trx.edit(&t.alpha.get::<MessageView>(question).await?)?.created()?.set(&asked)?;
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
    let edited = t.alpha.get::<MessageView>(question).await?.edited()?.expect("an edit says when it was made");
    let [asking, touched] = &tags().await?[..] else {
        panic!("the tag that says it was asked, then when it was touched")
    };
    assert_eq!(asking, &(Some("asked".to_string()), None), "the asking is not dated by the edit");
    assert_eq!(touched.0.as_deref(), Some(session_view::TOUCHED));
    assert!(touched.1.as_deref() > Some(asked_at), "its edit, after its asking: {touched:?}");
    assert_eq!(Freshness::since(edited), Freshness::Fresh);
    Ok(())
}

/// The tasks assigned to an agent stand in three sections of its group, by the status each is shown
/// with (D287, "Active Tasks lists only what is being worked on now; what is next up for the
/// session is its backlog, shown as a count"; D281, "A task on hold has the status on hold: it is
/// in progress nowhere"): one it started, and one it submitted for review, among its active tasks;
/// one it has yet to start, and one only proposed, in its backlog; and one it put on hold on hold,
/// tagged by the reason, until a release puts it back among the active tasks.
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
    ops::hold(&t.alpha, parked, reason).await?;

    // Each section of the tasks of the lead's group in alpha, the first: its rows' titles and tags.
    let sections = || async {
        let json = view(&t.alpha, Reader::Identity("tester")).await?;
        let listed = |section: &str| -> Vec<(String, String)> {
            let tagged = |row: &&Value| {
                let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
                (text(&row["title"]), text(&row["tags"][0]["text"]))
            };
            rows(&json, 0, section).iter().map(tagged).collect()
        };
        anyhow::Ok((listed("active_tasks"), listed("backlog"), listed("on_hold")))
    };
    let pair = |title: &str, tag: &str| (title.to_string(), tag.to_string());
    let (active, backlog, on_hold) = sections().await?;
    assert_eq!(active, [pair("Retry on disconnect", "in progress"), pair("Cap the backoff", "in review")]);
    assert_eq!(backlog, [pair("Log each retry", "open"), pair("Name the page", "proposed")]);
    assert_eq!(on_hold, [pair("Draw the panel", reason)]);

    ops::release(&t.alpha, parked).await?;
    let (active, _, on_hold) = sections().await?;
    assert_eq!(active.len(), 3, "released, it is worked on again: {active:?}");
    assert!(active.contains(&pair("Draw the panel", "in progress")) && on_hold.is_empty(), "{active:?}");
    Ok(())
}

/// A subagent's group says what it is doing, the first task it has in progress, and how many
/// active tasks it has; and a task on hold is in progress nowhere (D281, "A task on hold has the
/// status on hold: it is in progress nowhere"): put on hold, the task the subagent started is not
/// what it is doing and is no active task of its, and released, it is again.
#[tokio::test]
async fn a_subagent_is_not_doing_a_task_on_hold() -> Result<()> {
    let t = two().await?;
    let spec = CreateTask { title: "Retry on disconnect".into(), ..Default::default() };
    let task = ops::create_task(&t.alpha, t.tester, spec).await?;
    ops::start(&t.alpha, t.subagent, task, None).await?;
    // The tags of the subagent's group, the third: its role, its project, then what it is doing
    // and how many active tasks it has.
    let tags = || async {
        let json = view(&t.alpha, Reader::Identity("tester")).await?;
        let tags = json["principals"][2]["tags"].as_array().cloned().unwrap_or_default();
        anyhow::Ok(tags.iter().filter_map(|tag| tag["text"].as_str().map(str::to_string)).collect::<Vec<_>>())
    };
    assert_eq!(tags().await?, ["implementer", "alpha", "Retry on disconnect", "1 active task"]);
    ops::hold(&t.alpha, task, "waits for the merge of pull request 12").await?;
    assert_eq!(tags().await?, ["implementer", "alpha", "no active tasks"]);
    ops::release(&t.alpha, task).await?;
    assert_eq!(tags().await?, ["implementer", "alpha", "Retry on disconnect", "1 active task"]);
    Ok(())
}

/// A task an agent left on hold when its job ended stays in the session's view until someone
/// finishes it (D284, "The session view is the agent's status panel: Active Tasks, On Hold, and
/// under Waiting On You what its agents actually wait on the person for"). An implementer puts its
/// task on hold for a merge and retires: the view keeps a group for it, after the others, with the
/// task under On Hold and its reason, and nothing else of it, not the task it left in progress, the
/// one it had yet to start or the question it asked. The view listens to the tasks of the session's
/// retired principals as one read, and to no working set of theirs: the lead marking the task done
/// wakes it, and the group is gone; and a hold put on the task left in progress brings the group
/// back with that task.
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
    ops::hold(&t.alpha, parked, waits).await?;
    ops::post_message(&t.alpha, t.subagent, "Is the backoff doubled?", Priority::Next, asking(t.tester)).await?;
    ops::retire_principal(&t.alpha, "impl-sam").await?;

    // The groups of the view by name, and of the retired implementer's, the third where it has
    // one, its tags, its sections and its rows' titles.
    let shown = || async {
        let json = view(&t.alpha, Reader::Identity("tester")).await?;
        let texts = |values: &Value, key: &str| -> Vec<String> {
            values.as_array().into_iter().flatten().filter_map(|v| v[key].as_str().map(str::to_string)).collect()
        };
        let left = &json["principals"][2];
        let rows = rows(&json, 2, "on_hold").into_iter().cloned().collect::<Vec<_>>();
        anyhow::Ok((
            texts(&json["principals"], "title"),
            texts(&left["tags"], "text"),
            texts(&left["sections"], "section"),
            rows,
        ))
    };
    let (groups, tags, sections, rows) = shown().await?;
    assert_eq!(groups, ["lead-sam", "lead-sam", "impl-sam"]);
    assert_eq!(tags, ["implementer", "alpha", "no active tasks"]);
    assert_eq!(sections, ["on_hold"], "nothing else of a retired principal's is shown");
    let [row] = &rows[..] else { panic!("the one task it left on hold: {rows:?}") };
    assert_eq!((&row["title"], &row["tags"][0]["text"]), (&json!("Draw the panel"), &json!(waits)));
    assert_eq!(row["lines"], json!([format!("On hold: {waits}")]));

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
    assert_eq!(shown().await?.0, ["lead-sam", "lead-sam"], "finished, it is gone, and its agent's group with it");

    ops::hold(&t.alpha, under_way, "waits for an agent to take it up").await?;
    assert_eq!(following.next().await, Some(left_tasks), "the task alone changed");
    let (groups, _, sections, rows) = shown().await?;
    assert_eq!((groups.len(), sections), (3, vec!["on_hold".to_string()]));
    assert_eq!(rows.iter().map(|row| &row["title"]).collect::<Vec<_>>(), [&json!("Retry on disconnect")]);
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
    ops::post_message(&t.alpha, t.lead, "Should this task cover the page too?", Priority::Now, about).await?;
    ops::post_message(&t.alpha, t.lead, "Is the backoff doubled?", Priority::Next, asking(t.tester)).await?;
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
    ops::post_message(&t.alpha, t.lead, &text, Priority::Now, asking(t.tester)).await?;
    let intention = intentions::create(&t.alpha, t.tester, "Readers keep their place", String::new(), None).await?;
    let intention = intention.0.id();
    let about = format!("Is [[{}]] still what you want from the page, or has it changed?", intention.to_base64());
    ops::post_message(&t.alpha, t.lead, &about, Priority::Now, asking(t.tester)).await?;
    // A reference stored before what it names was taken away, as a text written in another store
    // can hold.
    let gone = EntityId::from_bytes([7; 32]);
    let trx = t.alpha.begin();
    trx.create(&Message {
        project: t.alpha.project(),
        author: Ref::new(t.lead),
        content: format!("Was [[{}]] ever finished, and by whom?", gone.to_base64()),
        priority: Priority::Now,
        status: MessageStatus::Active,
        created: 1,
        context: Json::new(json!({"to": t.tester.to_base64()})),
        task: None,
        anchor: None,
        scope: None,
        decision: None,
        reply_to: None,
        thread: None,
        resolved: None,
        resolved_by: None,
        edited: None,
        edited_by: None,
    })
    .await?;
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

/// The session's active intentions are those assigned to the principals of its own thread, of any
/// project, each once, however many of them hold it, one its principal of beta alone holds among
/// them: each titled by its title, its description alone its line, one with no description with no
/// line, and attributed apart from it to the speaker its quotation names, by name, on the day the
/// words were written down; another project's name a tag; one since fulfilled or withdrawn saying
/// so, when and why its closing says, in a line after its description, and in the next that it stays
/// until the session's principals that hold it take it off, each name once, and a tag; no path.
/// What is assigned to its subagent is not among them. What the person can do with each is tested beside the document
/// (`a_row_acts_as_the_persons_principal_where_the_intention_is_placed`, below).
#[tokio::test]
async fn the_active_intentions_are_those_assigned_to_the_sessions_own_thread() -> Result<()> {
    let t = two().await?;
    // An attribution names her in plain text: her name's whitespace made single spaces, and
    // nothing escaped as a line's Markdown would escape it.
    let ines = ops::ensure_principal(&t.alpha, "ines", "Ines\tMoreau (design)", PrincipalKind::Human, None).await?;
    let words = "The list stays where I left it.".to_string();
    let ours = intentions::create(&t.alpha, t.lead, "Readers keep their place", words, Some(ines)).await?;
    let theirs = intentions::create(&t.beta, t.their_tester, "Builds stay under a minute", String::new(), None).await?;
    let done = intentions::create(&t.alpha, ines, "Name the page", "A short name.".into(), None).await?;
    let subagents = intentions::create(&t.alpha, ines, "Draw the panel", String::new(), None).await?;
    let betas = intentions::create(&t.beta, t.their_tester, "Logs name their run", String::new(), None).await?;
    let dropped = intentions::create(&t.alpha, ines, "Keep a reading list", String::new(), None).await?;
    for it in [&ours, &theirs, &done, &dropped] {
        intentions::assign(&t.alpha, t.lead, it, t.lead).await?;
    }
    for it in [&ours, &dropped] {
        intentions::assign(&t.beta, t.their_lead, it, t.their_lead).await?;
    }
    intentions::assign(&t.beta, t.their_lead, &betas, t.their_lead).await?;
    intentions::assign(&t.alpha, t.subagent, &subagents, t.subagent).await?;
    intentions::fulfil(&t.alpha, ines, &done, None, None, None).await?;
    intentions::withdraw(&t.alpha, ines, &dropped, "the search team owns it", None, None).await?;

    let json = view(&t.alpha, Reader::Identity("tester")).await?;
    let section = &json["sections"][0];
    assert_eq!((&section["section"], &section["of"]), (&json!("active_intentions"), &json!(5)), "{json}");
    let row = |record: &(PlacementView, intentions::Parts)| -> Value {
        let id = json!(record.0.id().to_base64());
        section["records"].as_array().into_iter().flatten().find(|r| r["id"] == id).cloned().unwrap_or(Value::Null)
    };
    let day = date(ours.1 .1.created()?.unix_millis());
    let mut shown = row(&ours);
    shown["actions"] = json!([]);
    shown["tags"] = tags_but_touched(&shown);
    assert_eq!(
        shown,
        json!({
            "id": ours.0.id().to_base64(), "kind": "intention", "title": "Readers keep their place",
            "title_is_cut": false, "about": null, "tags": [],
            "lines": ["The list stays where I left it.", "In the words of Ines Moreau (design), who alone can retitle or withdraw it."],
            "attribution": {"by": "Ines Moreau (design)", "at": day}, "path": null, "actions": [],
        })
    );
    assert_eq!(
        (tags_but_touched(&row(&theirs)), &row(&theirs)["lines"]),
        (json!([{"text": "beta", "tone": null, "at": null}]), &json!([]))
    );
    assert_eq!((&row(&betas)["title"], tags_but_touched(&row(&betas))), (&json!("Logs name their run"), json!([])));
    let closure = t.alpha.component_of::<ClosedView>(&done.0).await?.expect("closed");
    let closed = date(closure.closed()?.expect("when it closed").unix_millis());
    let still = "It stays on this session until lead-sam takes it off.";
    assert_eq!(row(&done)["lines"], json!(["A short name.", format!("fulfilled on {closed}"), still]));
    assert_eq!(tags_but_touched(&row(&done)), json!([{"text": "fulfilled", "tone": "ended", "at": null}]));
    let closure = t.alpha.component_of::<ClosedView>(&dropped.0).await?.expect("closed");
    let closed = date(closure.closed()?.expect("when it closed").unix_millis());
    let why = format!("withdrawn on {closed}: the search team owns it");
    assert_eq!(row(&dropped)["lines"], json!([why, still]), "lead-sam of alpha and of beta, named once");
    assert_eq!(row(&subagents), Value::Null, "the subagent's is not the session's");
    Ok(())
}

/// Each action on an intention acts as the person's principal in the project the intention is
/// placed in, whichever principal of the session holds it: beta's intention as their principal of
/// beta, and alpha's as their principal of alpha. Its "Not for this session" takes it off every
/// principal of the session's own thread that holds it, of any project, and not the subagent's. One
/// in the person's own words, open, can be retitled and withdrawn; one in an agent's words says so
/// in a tag, so that the list shows which intentions the person never stated.
#[tokio::test]
async fn a_row_acts_as_the_persons_principal_where_the_intention_is_placed() -> Result<()> {
    let t = two().await?;
    let theirs = intentions::create(&t.beta, t.their_tester, "Builds stay under a minute", String::new(), None).await?;
    let inferred = intentions::create(&t.alpha, t.lead, "Logs name their run", String::new(), None).await?;
    for it in [&theirs, &inferred] {
        intentions::assign(&t.alpha, t.lead, it, t.lead).await?;
        intentions::assign(&t.beta, t.their_lead, it, t.their_lead).await?;
    }
    intentions::assign(&t.alpha, t.subagent, &inferred, t.subagent).await?;

    let json = view(&t.alpha, Reader::Identity("tester")).await?;
    let row = |record: &(PlacementView, intentions::Parts)| -> Value {
        let id = json!(record.0.id().to_base64());
        let rows = json["sections"][0]["records"].as_array().into_iter().flatten();
        rows.clone().find(|r| r["id"] == id).cloned().unwrap_or(Value::Null)
    };
    let labels = |row: &Value| -> Vec<String> {
        row["actions"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|a| a["label"].as_str().map(str::to_string))
            .collect()
    };
    let by = |row: &Value| -> Vec<Value> {
        row["actions"].as_array().into_iter().flatten().map(|a| a["by"].clone()).collect()
    };
    let holders = json!({"unassign": {"from": [t.lead.to_base64(), t.their_lead.to_base64()]}});

    let in_beta = row(&theirs);
    let all = ["Respond", "Edit title", "This is not my intention", "Not for this session"];
    assert_eq!(labels(&in_beta), all, "{in_beta}");
    assert!(by(&in_beta).iter().all(|p| *p == json!(t.their_tester.to_base64())), "{in_beta}");
    assert_eq!(in_beta["actions"][3]["act"], holders);

    let in_alpha = row(&inferred);
    assert_eq!(labels(&in_alpha), ["Respond", "Not for this session"], "{in_alpha}");
    assert!(by(&in_alpha).iter().all(|p| *p == json!(t.tester.to_base64())), "{in_alpha}");
    assert_eq!(in_alpha["actions"][1]["act"], holders, "the subagent's assignment stays");
    assert_eq!(tags_but_touched(&in_alpha), json!([{"text": "in lead-sam's words", "tone": null, "at": null}]));
    assert_eq!(in_alpha["lines"], json!(["In the words of lead-sam, who alone can retitle or withdraw it."]));
    Ok(())
}

/// How long a test waits for a live read to call before it fails as one that never came.
const NEVER: Duration = Duration::from_secs(60);

/// A view's live reads, opened as a follower opens them, each saying which it is when it calls.
struct Following {
    listening: Vec<(LiveRead, Listening)>,
    calls: mpsc::UnboundedReceiver<LiveRead>,
    heard: BTreeMap<LiveRead, usize>,
}

impl Following {
    fn open(graph: &ProjectGraph, reads: BTreeSet<LiveRead>) -> Result<Following> {
        let (tx, calls) = mpsc::unbounded_channel();
        let mut listening = Vec::new();
        for read in reads {
            let (tx, which) = (tx.clone(), read.clone());
            let call = Arc::new(move |()| {
                let _ = tx.send(which.clone());
            });
            listening.push((read.clone(), read.listen(graph, call)?));
        }
        Ok(Following { listening, calls, heard: BTreeMap::new() })
    }

    /// Returns once `read` has called `times` times in all, its first results the first; fails the
    /// test when a minute passes first, or where a read's query failed ([`Following::next`]). The
    /// minute only detects a call that never comes: what orders the test is the call itself.
    async fn until(&mut self, read: &LiveRead, times: usize) {
        while self.heard.get(read).copied().unwrap_or(0) < times {
            if self.next().await.is_none() {
                panic!("{read:?} did not call {times} times within {}s", NEVER.as_secs());
            }
        }
    }

    /// The next call of any read, naming the read, or none when a minute passes first; fails the
    /// test where a read's query failed, which Ankurah gives up on without a call.
    async fn next(&mut self) -> Option<LiveRead> {
        let call = tokio::time::timeout(NEVER, self.calls.recv()).await;
        for (read, listening) in &self.listening {
            assert_eq!(listening.failure(), None, "{read:?}");
        }
        let read = call.ok()?.expect("the live reads stay open while the test runs");
        *self.heard.entry(read.clone()).or_default() += 1;
        Some(read)
    }
}

/// The attribution of the view's first active intention.
async fn byline(graph: &ProjectGraph) -> Result<Value> {
    Ok(view(graph, Reader::Identity("tester")).await?["sections"][0]["records"][0]["attribution"].clone())
}

/// Whose words an active intention holds is followed where it is now recorded, beside the
/// intention: its quotation's speaker corrected, as another of the Commons' readers may correct it,
/// changes the quotation alone, and its relation retracted changes the relation alone, and each
/// wakes the view, whose next read says what changed.
#[tokio::test]
async fn a_change_to_an_active_intentions_quotation_or_its_relation_alone_wakes_the_view() -> Result<()> {
    let t = two().await?;
    let ines = ops::ensure_principal(&t.alpha, "ines", "Ines", PrincipalKind::Human, None).await?;
    let omar = ops::ensure_principal(&t.alpha, "omar", "Omar", PrincipalKind::Human, None).await?;
    let words = "The list stays where I left it.".to_string();
    let it = intentions::create(&t.alpha, t.lead, "Readers keep their place", words, Some(ines)).await?;
    intentions::assign(&t.alpha, t.lead, &it, t.lead).await?;
    let [joining] = &t.alpha.relations_to(it.0.id(), Some(RelationKind::RelatesTo)).await?[..] else {
        panic!("one quotation")
    };
    let quotation: PlacementView = t.alpha.get(joining.from_id()?).await?;
    let (quoted, joined) = (LiveRead::Quotation(quotation.id()), LiveRead::QuotationsOf(it.0.id()));
    let reads = session_view::read(&t.alpha, "s1", Reader::Identity("tester")).await?.live_reads();
    assert!(reads.contains(&quoted) && reads.contains(&joined), "{reads:?}");
    let mut following = Following::open(&t.alpha, reads)?;
    following.until(&quoted, 1).await;
    following.until(&joined, 1).await;
    assert_eq!(byline(&t.alpha).await?["by"], "Ines");

    let trx = t.alpha.begin();
    trx.edit_placed::<Attribution>(&quotation)?.speaker()?.set(&Some(Ref::new(omar)))?;
    trx.commit().await?;
    following.until(&quoted, 2).await;
    assert_eq!(byline(&t.alpha).await?["by"], "Omar");

    let trx = t.alpha.begin();
    trx.edit(joining)?.status()?.set(&RelationStatus::Retracted)?;
    trx.commit().await?;
    following.until(&joined, 2).await;
    assert_eq!(byline(&t.alpha).await?, Value::Null, "no quotation supports it");
    Ok(())
}

/// The task a question is about is listened to wherever it is, so that its lozenge is drawn again
/// when the task alone changes. Renamed, the task changes and nothing else does: the view wakes
/// through the task's own live read, the only one that calls, and its next read names the task
/// anew. Moved to another project, the task keeps its id, and the view listens to it there: renamed
/// in that project, and then finished there, it wakes the view each time, and the lozenge leads
/// to that project's page and says that the task has ended.
#[tokio::test]
async fn a_change_to_the_task_a_question_is_about_alone_wakes_the_view() -> Result<()> {
    let t = two().await?;
    let spec = CreateTask { title: "Retry on disconnect".into(), ..Default::default() };
    let task = ops::create_task(&t.alpha, t.tester, spec).await?;
    let about = MessageContext { task_id: Some(task), ..asking(t.tester) };
    ops::post_message(&t.alpha, t.lead, "Should this task cover the page too?", Priority::Now, about).await?;
    let about_task = LiveRead::AboutTask(task);
    // The view's live reads, opened as a follower that has just read the view opens them, each
    // past its first results.
    let following = || async {
        let reads = session_view::read(&t.alpha, "s1", Reader::Identity("tester")).await?.live_reads();
        assert!(reads.contains(&about_task), "the view does not listen to the task its question is about: {reads:?}");
        let mut following = Following::open(&t.alpha, reads.clone())?;
        for read in &reads {
            following.until(read, 1).await;
        }
        anyhow::Ok(following)
    };
    // The lozenge on the question's row, as the view read again shows it.
    let lozenge = || async {
        let json = view(&t.alpha, Reader::Identity("tester")).await?;
        anyhow::Ok(rows(&json, 0, "waits_on_you")[0]["about"].clone())
    };
    let titled = |title: &str| Amend { title: Some(title.into()), ..Default::default() };
    let page_of = |project: &ProjectRecord| format!("?p={}#/tasks/{}", project.uuid, task.to_base64());
    let projects = t.alpha.projects().await?;
    let project = |name: &str| projects.iter().find(|p| p.name == name).expect("a project of the node");

    let mut first = following().await?;
    ops::amend(&t.alpha, task, titled("Retry twice")).await?;
    assert_eq!(first.next().await, Some(about_task.clone()), "the task alone changed");
    assert_eq!(lozenge().await?, json!({"title": "Retry twice", "tone": null, "path": page_of(project("alpha"))}));
    drop(first);

    let folders = tempfile::tempdir()?;
    let paths = Paths { runtime_dir: folders.path().join("run"), data_dir: folders.path().join("data") };
    paths.ensure()?;
    let lock = MoveLock::take(&paths, || panic!("no other move holds the lock")).await?;
    let to_beta = Destination::named(&t.alpha, "beta", None).await?;
    task_move::place(&t.alpha, &[task], to_beta, lock).await?.make(&t.alpha, t.tester, None).await?;
    assert_eq!(lozenge().await?["path"], page_of(project("beta")));

    let mut second = following().await?;
    ops::amend(&t.beta, task, titled("Retry three times")).await?;
    assert_eq!(second.next().await, Some(about_task.clone()), "the task alone changed, in beta");
    ops::transition(&t.beta, t.their_tester, task, Verb::Done, None).await?;
    second.until(&about_task, 3).await;
    assert_eq!(
        lozenge().await?,
        json!({"title": "Retry three times", "tone": "ended", "path": page_of(project("beta"))})
    );
    Ok(())
}

/// A relation as a writer that left a field out stores one: by a model of the name fwd's relation
/// is read by, with fewer properties.
mod sparse {
    use ankurah::property::{Json, Ref};
    use ankurah::{EntityId, Model};
    use fwd_core::model::{Principal, Project, RelationKind, RelationStatus};
    use serde::{Deserialize, Serialize};

    /// A relation with no creation time.
    #[derive(Model, Debug, Clone, Serialize, Deserialize)]
    #[model(no_ffi)]
    pub struct Relation {
        pub project: Ref<Project>,
        #[active_type(LWW)]
        pub kind: RelationKind,
        pub from_id: EntityId,
        pub to_id: EntityId,
        #[active_type(LWW)]
        pub status: RelationStatus,
        pub created_by: Ref<Principal>,
        pub via: Json,
    }
}

/// An accepted `assigned_to` from `intention` to `principal`, made at `created`, written as a write
/// from another node leaves one, so that when it was made does not rest on this machine's clock.
async fn assigned_at(t: &Two, intention: EntityId, principal: EntityId, created: i64) -> Result<()> {
    let trx = t.alpha.begin();
    trx.create(&Relation {
        project: t.alpha.project(),
        kind: RelationKind::AssignedTo,
        from_id: intention,
        to_id: principal,
        status: RelationStatus::Accepted,
        created_by: Ref::new(principal),
        created,
        via: Json::new(json!({})),
        note: None,
        position: None,
        closed_by: None,
        closed: None,
        closed_reason: None,
    })
    .await?;
    trx.commit().await?;
    Ok(())
}

/// An intention's row says when it was last touched: the later of its own last change, which is
/// its making, then its last rewording, then its end, and the moment it came to the session, its
/// assignment to a principal of the session's own thread, the latest where several hold it.
#[tokio::test]
async fn an_intention_is_dated_by_the_later_of_its_last_change_and_its_coming_to_the_session() -> Result<()> {
    let t = two().await?;
    let it = intentions::create(&t.alpha, t.tester, "Readers keep their place", "As I left it.".into(), None).await?;
    // Assigned long before it was made, as far as the relation says: its making is the later.
    assigned_at(&t, it.0.id(), t.lead, 1_000).await?;
    let touched = || async {
        let json = view(&t.alpha, Reader::Identity("tester")).await?;
        let row = &json["sections"][0]["records"][0];
        let last = row["tags"].as_array().and_then(|tags| tags.last()).cloned().unwrap_or(Value::Null);
        assert_eq!(last["text"], session_view::TOUCHED, "{json}");
        anyhow::Ok(last["at"].as_str().unwrap_or_default().to_string())
    };
    let made = touched().await?;
    assert!(made.as_str() > "2026" && made.as_str() < "2100", "when it was made, not when it was assigned: {made}");

    // A second later, so that the change shows in a time that counts whole seconds.
    let a_second = Duration::from_millis(1_100);
    tokio::time::sleep(a_second).await;
    assert!(intentions::reword(&t.alpha, t.tester, &it, Some("Readers keep their places"), None, None, None).await?);
    let reworded = touched().await?;
    assert!(reworded > made, "its last rewording: {reworded} after {made}");
    assert!(t.alpha.component_of::<EditedView>(&it.0).await?.is_some());

    tokio::time::sleep(a_second).await;
    intentions::fulfil(&t.alpha, t.tester, &it, None, None, None).await?;
    let ended = touched().await?;
    assert!(ended > reworded, "its end: {ended} after {reworded}");

    // Its principal of beta, of the same thread, is assigned it in 2100: the latest assignment, and
    // later than any change.
    assigned_at(&t, it.0.id(), t.their_lead, 4_102_444_800_000).await?;
    assert_eq!(touched().await?, "2100-01-01T00:00:00Z");
    Ok(())
}

/// An assignment that cannot be followed fails nothing: one of an id that names nothing, and one
/// whose relation has no creation time, as a writer that left the field out stores one, are
/// counted in the section's line, beside the intention that can be read.
#[tokio::test]
async fn an_assignment_that_cannot_be_followed_is_counted_beside_the_rest() -> Result<()> {
    let t = two().await?;
    let ours = intentions::create(&t.alpha, t.lead, "Readers keep their place", String::new(), None).await?;
    intentions::assign(&t.alpha, t.lead, &ours, t.lead).await?;
    let trx = t.alpha.begin();
    trx.create(&Relation {
        project: t.alpha.project(),
        kind: RelationKind::AssignedTo,
        from_id: EntityId::from_bytes([0; 32]),
        to_id: t.lead,
        status: RelationStatus::Accepted,
        created_by: Ref::new(t.lead),
        created: 1,
        via: Json::new(json!({})),
        note: None,
        position: None,
        closed_by: None,
        closed: None,
        closed_reason: None,
    })
    .await?;
    trx.commit().await?;
    let trx = t.node.begin();
    trx.create(&sparse::Relation {
        project: t.alpha.project(),
        kind: RelationKind::AssignedTo,
        from_id: ours.0.id(),
        to_id: t.lead,
        status: RelationStatus::Accepted,
        created_by: Ref::new(t.lead),
        via: Json::new(json!({})),
    })
    .await?;
    trx.commit().await?;

    let json = view(&t.alpha, Reader::Identity("tester")).await?;
    let section = &json["sections"][0];
    let titles: Vec<&Value> = section["records"].as_array().into_iter().flatten().map(|r| &r["title"]).collect();
    assert_eq!(titles, [&json!("Readers keep their place")], "{json}");
    assert_eq!(section["lines"], json!(["fwd could not read 2 of the intentions assigned to this session."]));
    Ok(())
}

/// Records the conversation `conversation` for the session the desktop app's id `app` names, as the
/// first command that carries the two does where the app's record of the session lists the
/// conversation alone.
async fn record(graph: &ProjectGraph, conversation: &str, app: &str) -> Result<()> {
    let listed = |_: &str| AppRecord::Lists(vec![conversation.to_string()]);
    let found = session_key::find(graph, conversation, Some(app), listed).await?;
    found.recording.expect("the conversation to record").write(graph).await?;
    Ok(())
}

/// The view of a conversation no command has recorded, on a store that holds more records than
/// SQLite takes values in one statement and no record of a conversation (`common`): it is read, and
/// every live read it opens calls with its first results, while the store holds no record of a
/// conversation and once it holds one. The first view listens for any record of a conversation,
/// and the first record of another conversation wakes it; read again, the view listens for the
/// conversation's own records in place of that read, and the conversation's record wakes it.
#[tokio::test]
async fn the_view_of_an_unrecorded_conversation_follows_it_on_a_store_too_large_to_read_whole() -> Result<()> {
    let (store, cap) = common::store_to_cap().await?;
    let t = two_over(store).await?;
    cap.lower().await?;
    let (unrecorded, other) = ("33333333-3333-4333-8333-333333333333", "22222222-2222-4222-8222-222222222222");
    let reads = async || {
        Ok::<_, anyhow::Error>(session_view::read(&t.alpha, unrecorded, Reader::Identity("tester")).await?.live_reads())
    };
    let first_reads = reads().await?;
    let mut first = Following::open(&t.alpha, first_reads.clone())?;
    for read in &first_reads {
        first.until(read, 1).await;
    }
    assert!(first_reads.contains(&LiveRead::AnySessionConversation), "{first_reads:?}");
    record(&t.alpha, other, "local_y").await?;
    let woke = first.next().await.expect("the first record of a conversation wakes the view");
    assert_eq!(woke, LiveRead::AnySessionConversation);

    let awaited = LiveRead::session_of_conversation(&t.alpha, unrecorded).await?;
    assert!(matches!(awaited, LiveRead::SessionOfConversation(_)), "{awaited:?}");
    let again = reads().await?;
    assert!(again.contains(&awaited) && !again.contains(&woke), "{again:?}");
    let mut second = Following::open(&t.alpha, again.clone())?;
    for read in &again {
        second.until(read, 1).await;
    }
    record(&t.alpha, unrecorded, "local_x").await?;
    second.until(&awaited, 2).await;
    Ok(())
}

/// The view asked for by a conversation's id follows that conversation's records once one names its
/// session too, so that it hears the back-out undo it. The back-out puts the session's lead back
/// under the conversation and undoes the conversation's record, as two changes. The first wakes the
/// view through the session's principals: read again, it finds the session by the record still, and
/// shows it under its key, where no principal is bound any more. The second changes no principal,
/// and wakes the view through the conversation's records alone, no other change coming to it: read
/// again, the view shows the conversation keyed by its own id, with the lead.
#[tokio::test]
async fn the_view_asked_for_by_a_recorded_conversation_hears_its_record_undone() -> Result<()> {
    let t = two().await?;
    let (conversation, app) = ("33333333-3333-4333-8333-333333333333", "local_x");
    record(&t.alpha, conversation, app).await?;
    let under = |id: &str| format!("claude-code:{id}/main");
    let kim =
        ops::add_principal(&t.alpha, "lead-kim", Some(AgentRole::Lead), None, None, None, Some(&under(app))).await?;
    let read = async || session_view::read(&t.alpha, conversation, Reader::Identity("tester")).await;
    // The session a view reads, and the names of the principals it shows.
    let shown = |held: &Held| {
        let names: Vec<String> = held.document(PAGE).principals.into_iter().map(|group| group.title).collect();
        (held.session.clone(), names)
    };
    let records = LiveRead::session_of_conversation(&t.alpha, conversation).await?;
    let alpha = t.alpha.projects().await?.into_iter().find(|p| p.name == "alpha").expect("alpha");
    let principals = LiveRead::SessionPrincipals { project: alpha, session: app.into() };

    let held = read().await?;
    assert_eq!(shown(&held), (app.to_string(), vec!["lead-kim".to_string()]));
    let reads = held.live_reads();
    assert!(reads.contains(&records), "the view does not listen to its conversation's records: {reads:?}");
    assert!(reads.contains(&principals), "{reads:?}");
    let mut first = Following::open(&t.alpha, reads.clone())?;
    for read in &reads {
        first.until(read, 1).await;
    }
    let trx = t.alpha.begin();
    trx.edit(&t.alpha.get::<PrincipalView>(kim).await?)?.subject()?.set(&Some(under(conversation)))?;
    trx.commit().await?;
    first.until(&principals, 2).await;
    drop(first);

    let held = read().await?;
    assert_eq!(shown(&held), (app.to_string(), Vec::new()), "the record names the session still");
    let reads = held.live_reads();
    assert!(reads.contains(&records), "the view does not listen to its conversation's records: {reads:?}");
    let mut second = Following::open(&t.alpha, reads.clone())?;
    for read in &reads {
        second.until(read, 1).await;
    }
    for record in t.alpha.sessions_of_conversation(conversation).await? {
        let trx = t.alpha.graph_of(&record)?.begin();
        trx.edit(&record)?.undone()?.set(&Some(fwd_core::now_ms()))?;
        trx.commit().await?;
    }
    let woke = second.next().await.expect("the undoing of the conversation's record wakes the view");
    assert_eq!(woke, records);
    assert_eq!(shown(&read().await?), (conversation.to_string(), vec!["lead-kim".to_string()]));
    Ok(())
}
