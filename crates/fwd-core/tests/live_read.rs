//! The live forms of the reads of what an agent holds (`ProjectGraph::query_unfinished_tasks_assigned_to`,
//! `query_unfinished_tasks_assigned_to_any`, `query_relations_to_any`, `query_open_questions_by`,
//! `query_open_questions_to`, `query_answers_to_any`, `query_messages_about`), over two projects of one
//! node: each holds what its read reads, by the principal's id, several principals', the questions' or
//! the task's, wherever the records are, and lets a record go once it no longer matches, so that a view
//! following a session hears of what was added, changed or closed in any project; and the live form of
//! following an id one of those records holds (`query_followed`), which holds the record that id
//! names; and the live read of the principals bound to a session's agents, by either name of the
//! session.

use ankurah::changes::{ChangeSet, ItemChange};
use ankurah::property::{Json, Ref};
use ankurah::signals::{Peek, Subscribe};
use ankurah::{policy::DEFAULT_CONTEXT, EntityId, LiveQuery, View};
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;
use fwd_core::durable;
use fwd_core::messages::MessageParts;
use fwd_core::model::*;
use fwd_core::ops::{self, CreateTask, MessageContext};
use fwd_core::project_graph::{ProjectGraph, RecordViews};
use fwd_core::rules::Verb;
use fwd_core::subject::SessionName;
use fwd_core::working_set::Known;
use serde_json::json;
use std::collections::BTreeSet;

/// alpha and beta over one store in memory; `agent` is alpha's agent, `person` beta's person.
struct Two {
    alpha: ProjectGraph,
    beta: ProjectGraph,
    agent: EntityId,
    person: EntityId,
}

async fn two() -> Result<Two> {
    let node = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
    let ctx = node.context_async(DEFAULT_CONTEXT).await?;
    let alpha = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "alpha").await?;
    let beta = ProjectGraph::ensure(ctx, uuid::Uuid::new_v4(), "beta").await?;
    let agent = ops::ensure_principal(&alpha, "lead-sam", "lead-sam", PrincipalKind::Agent, None).await?;
    let person = ops::ensure_principal(&beta, "tester", "tester", PrincipalKind::Human, None).await?;
    Ok(Two { alpha, beta, agent, person })
}

/// The ids of what `query` holds once it has its first results.
async fn held<R: RecordViews>(query: &LiveQuery<R>) -> Result<BTreeSet<EntityId>> {
    query.wait_initialized().await?;
    Ok(query.peek().iter().map(|read| read.own().id()).collect())
}

fn ids(of: &[EntityId]) -> BTreeSet<EntityId> {
    of.iter().copied().collect()
}

fn asking(to: EntityId) -> MessageContext {
    MessageContext { to: Some(to.to_base64()), ..Default::default() }
}

/// A task of alpha's assigned to alpha's agent is held by the live read opened through beta's
/// graph, as it is wherever the task is, until it is done; a task no one holds is not.
#[tokio::test]
async fn the_tasks_assigned_to_a_principal_are_followed_wherever_they_are_until_finished() -> Result<()> {
    let t = two().await?;
    let create = |title: &str| CreateTask { title: title.into(), ..Default::default() };
    let task = ops::create_task(&t.alpha, t.agent, create("Cap the backoff")).await?;
    ops::create_task(&t.alpha, t.agent, create("No one's")).await?;
    let assigned = t.beta.query_unfinished_tasks_assigned_to(t.agent)?;
    assert_eq!(held(&assigned).await?, ids(&[]));
    ops::assign(&t.alpha, t.agent, task, Some(t.agent)).await?;
    assert_eq!(held(&assigned).await?, ids(&[task]));
    ops::transition(&t.alpha, t.agent, task, Verb::Start, None).await?;
    ops::transition(&t.alpha, t.agent, task, Verb::Done, None).await?;
    assert_eq!(held(&assigned).await?, ids(&[]), "a finished task leaves");
    Ok(())
}

/// The tasks assigned to any of several principals are held by one live read, wherever they are,
/// each until it is done, and read at once by the read it is the live form of; a task of another
/// principal's, or of no one's, is not among them, and no principal has no tasks.
#[tokio::test]
async fn the_tasks_assigned_to_any_of_several_principals_are_followed_wherever_they_are_until_finished() -> Result<()> {
    let t = two().await?;
    let other = ops::ensure_principal(&t.beta, "impl-sam", "impl-sam", PrincipalKind::Agent, None).await?;
    let create = |title: &str| CreateTask { title: title.into(), ..Default::default() };
    let ours = ops::create_task(&t.alpha, t.agent, create("Cap the backoff")).await?;
    let theirs = ops::create_task(&t.beta, t.person, create("Draw the panel")).await?;
    let persons = ops::create_task(&t.beta, t.person, create("Rule on the name")).await?;
    ops::create_task(&t.alpha, t.agent, create("No one's")).await?;
    ops::assign(&t.alpha, t.agent, ours, Some(t.agent)).await?;
    ops::assign(&t.beta, t.person, theirs, Some(other)).await?;
    ops::assign(&t.beta, t.person, persons, Some(t.person)).await?;
    let both = ids(&[t.agent, other]);
    let assigned = t.beta.query_unfinished_tasks_assigned_to_any(&both)?;
    assert_eq!(held(&assigned).await?, ids(&[ours, theirs]));
    let read: BTreeSet<EntityId> =
        t.alpha.unfinished_tasks_assigned_to_any(&both).await?.iter().map(|(task, _)| task.id()).collect();
    assert_eq!(read, ids(&[ours, theirs]));
    ops::transition(&t.beta, t.person, theirs, Verb::Done, None).await?;
    assert_eq!(held(&assigned).await?, ids(&[ours]), "a finished task leaves");
    assert!(t.alpha.unfinished_tasks_assigned_to_any(&BTreeSet::new()).await?.is_empty());
    Ok(())
}

/// The relations of one kind to any of several principals are held by one live read, whichever project
/// made them, and read at once by the read it is the live form of; one of another kind to one of them,
/// and one of that kind to another principal, are not among them, and no principal has none. One that
/// is retracted stays among them, and its retraction is told.
#[tokio::test]
async fn the_relations_of_one_kind_to_any_of_several_principals_are_followed_wherever_they_were_made() -> Result<()> {
    let t = two().await?;
    let other = ops::ensure_principal(&t.beta, "impl-sam", "impl-sam", PrincipalKind::Agent, None).await?;
    let from = EntityId::from_bytes([9; 32]);
    let relate = async |graph: &ProjectGraph, to: EntityId, kind: RelationKind| {
        let relation = Relation {
            project: graph.project(),
            from_id: from,
            kind,
            to_id: to,
            status: RelationStatus::Accepted,
            created_by: Ref::new(t.person),
            created: 0,
            via: Json::new(json!({})),
            note: None,
            position: None,
            closed_by: None,
            closed: None,
            closed_reason: None,
            last_used: None,
        };
        let trx = graph.begin();
        let made = trx.create(&relation).await?.id();
        trx.commit().await?;
        Ok::<_, anyhow::Error>(made)
    };
    let both = ids(&[t.agent, other]);
    let attached = t.beta.query_relations_to_any(&both, RelationKind::AttachedTo)?;
    assert_eq!(held(&attached).await?, ids(&[]));
    let ours = relate(&t.alpha, t.agent, RelationKind::AttachedTo).await?;
    let theirs = relate(&t.beta, other, RelationKind::AttachedTo).await?;
    relate(&t.alpha, t.agent, RelationKind::TouchedBy).await?;
    relate(&t.beta, t.person, RelationKind::AttachedTo).await?;
    assert_eq!(held(&attached).await?, ids(&[ours, theirs]));
    let read = t.alpha.relations_to_any(&both, RelationKind::AttachedTo).await?;
    assert_eq!(read.iter().map(|r| r.id()).collect::<BTreeSet<_>>(), ids(&[ours, theirs]));

    let (told, mut changed) = tokio::sync::mpsc::unbounded_channel();
    let _telling = attached.subscribe(move |changes: ChangeSet<RelationView>| {
        for change in &changes.changes {
            if let ItemChange::Update { item, .. } = change {
                let _ = told.send((item.id(), item.status().ok()));
            }
        }
    });
    let trx = t.alpha.begin();
    trx.edit(read.iter().find(|r| r.id() == ours).expect("read"))?.status()?.set(&RelationStatus::Retracted)?;
    trx.commit().await?;
    let told = tokio::time::timeout(std::time::Duration::from_secs(60), changed.recv()).await?;
    assert_eq!(told, Some((ours, Some(RelationStatus::Retracted))));
    assert_eq!(held(&attached).await?, ids(&[ours, theirs]), "a retracted one stays");

    let none = BTreeSet::new();
    assert!(t.alpha.relations_to_any(&none, RelationKind::AttachedTo).await?.is_empty());
    assert_eq!(held(&t.alpha.query_relations_to_any(&none, RelationKind::AttachedTo)?).await?, ids(&[]));
    Ok(())
}

/// The questions a principal asked and those asked of it by its id are followed wherever they
/// are, until resolved; a message that asks no one is in neither.
#[tokio::test]
async fn the_questions_by_and_to_a_principal_are_followed_wherever_they_are_until_resolved() -> Result<()> {
    let t = two().await?;
    let by = t.alpha.query_open_questions_by(t.agent)?;
    let to = t.alpha.query_open_questions_to(t.agent)?;
    assert_eq!((held(&by).await?, held(&to).await?), (ids(&[]), ids(&[])));
    let asked = ops::post_message(
        &t.alpha,
        t.agent,
        "Should the primer name the page?",
        MessagePriority::Now,
        asking(t.person),
    )
    .await?;
    let asked_of =
        ops::post_message(&t.beta, t.person, "How long a wait?", MessagePriority::Now, asking(t.agent)).await?;
    ops::post_message(
        &t.beta,
        t.person,
        "A comment that asks no one.",
        MessagePriority::Next,
        MessageContext::default(),
    )
    .await?;
    assert_eq!((held(&by).await?, held(&to).await?), (ids(&[asked]), ids(&[asked_of])));
    ops::resolve_message(&t.alpha, t.agent, asked).await?;
    ops::resolve_message(&t.beta, t.person, asked_of).await?;
    assert_eq!((held(&by).await?, held(&to).await?), (ids(&[]), ids(&[])), "a resolved question leaves");
    Ok(())
}

/// The answers to several questions are followed by one read wherever they are written: a reply to any
/// of them, and a reply to a reply in the thread it opens; a message of another thread is not among
/// them.
#[tokio::test]
async fn the_answers_in_the_threads_of_several_questions_are_followed_wherever_they_are_written() -> Result<()> {
    let t = two().await?;
    let question = ops::post_message(
        &t.alpha,
        t.agent,
        "Should the primer name the page?",
        MessagePriority::Now,
        asking(t.person),
    )
    .await?;
    let another =
        ops::post_message(&t.beta, t.agent, "How long a wait?", MessagePriority::Next, asking(t.person)).await?;
    let answers = t.alpha.query_answers_to_any(&BTreeSet::from([question, another]))?;
    assert_eq!(held(&answers).await?, ids(&[]));
    let reply = MessageContext { reply_to: Some(question), ..Default::default() };
    let first = ops::post_message(&t.beta, t.person, "Not yet.", MessagePriority::Next, reply).await?;
    let again = MessageContext { reply_to: Some(first), ..Default::default() };
    let second =
        ops::post_message(&t.beta, t.person, "No: the pane links there.", MessagePriority::Next, again).await?;
    ops::post_message(&t.beta, t.person, "Another thread.", MessagePriority::Next, MessageContext::default()).await?;
    let reply = MessageContext { reply_to: Some(another), ..Default::default() };
    let to_another = ops::post_message(&t.alpha, t.person, "A minute.", MessagePriority::Next, reply).await?;
    assert_eq!(held(&answers).await?, ids(&[first, second, to_another]));
    Ok(())
}

/// The comments on a task are followed wherever they are written: a hold's, which the task's own live
/// read hears of only as its status changes, is among them, and an edit of it, which changes nothing of
/// the task, is told; a comment on another task is not among them.
#[tokio::test]
async fn the_comments_on_a_task_are_followed_and_an_edit_of_one_is_told() -> Result<()> {
    let t = two().await?;
    let create = |title: &str| CreateTask { title: title.into(), ..Default::default() };
    let task = ops::create_task(&t.alpha, t.agent, create("Cap the backoff")).await?;
    let other = ops::create_task(&t.alpha, t.agent, create("Another")).await?;
    let comments = t.beta.query_messages_about("task", task)?;
    assert_eq!(held(&comments).await?, ids(&[]));
    ops::hold(&t.alpha, t.agent, other, "waits for nothing here").await?;
    ops::hold(&t.alpha, t.agent, task, "waits for the merge").await?;
    let comment = ops::messages_about(&t.alpha, "task", task).await?.remove(0).0.id();
    assert_eq!(held(&comments).await?, ids(&[comment]));

    let changed = t.alpha.get::<TaskView>(task).await?.updated()?;
    let (told, mut edits) = tokio::sync::mpsc::unbounded_channel();
    let _telling = comments.subscribe(move |changes: ChangeSet<(PlacementView, MessageParts)>| {
        for change in &changes.changes {
            if let ItemChange::Update { item: (_, (said, ..)), .. } = change {
                let _ = told.send(ops::text(said.content()).ok());
            }
        }
    });
    ops::edit_message(&t.alpha, t.agent, comment, "waits for the review").await?;
    let edit = tokio::time::timeout(std::time::Duration::from_secs(60), edits.recv()).await?;
    assert_eq!(edit.flatten().as_deref(), Some("waits for the review"));
    assert_eq!(t.alpha.get::<TaskView>(task).await?.updated()?, changed, "the task is as it was");
    Ok(())
}

/// A task followed by its id is held by the live read opened through another project's graph, as
/// it is wherever the task is, finished or not; another task is not, and an id no task has holds
/// nothing.
#[tokio::test]
async fn a_task_followed_by_its_id_is_held_wherever_it_is_and_once_finished_too() -> Result<()> {
    let t = two().await?;
    let create = |title: &str| CreateTask { title: title.into(), ..Default::default() };
    let task = ops::create_task(&t.alpha, t.agent, create("Cap the backoff")).await?;
    ops::create_task(&t.alpha, t.agent, create("Another")).await?;
    let followed = t.beta.query_followed::<TaskView>(task)?;
    assert_eq!(held(&followed).await?, ids(&[task]));
    ops::transition(&t.alpha, t.agent, task, Verb::Done, None).await?;
    assert_eq!(held(&followed).await?, ids(&[task]), "a finished task stays");
    assert_eq!(held(&t.beta.query_followed::<TaskView>(t.agent)?).await?, ids(&[]), "a principal's id");
    Ok(())
}

/// The principals a reader of the session `name` listens to in alpha, by the subjects the node holds
/// now.
async fn bound_to_session(t: &Two, name: &str) -> Result<LiveQuery<PrincipalView>> {
    let named = SessionName::parse(name)?.find(&t.alpha, &Known::read(&t.alpha).await?).await?;
    let [listened] = &named.listened[..] else { panic!("one: {named:?}") };
    Ok(t.alpha.query::<PrincipalView>(listened.selection()?)?.into())
}

/// Names an implementer of alpha `name`, bound to `subject`.
async fn add(t: &Two, name: &str, subject: &str) -> Result<EntityId> {
    ops::add_principal(&t.alpha, name, Some(AgentRole::Implementer), None, None, None, Some(subject)).await
}

/// The principals bound to an agent of a session named in full, its own thread's and its subagent's,
/// are followed in their project, and a principal of another session, one whose key starts with this
/// one's or another issuer's under the same key, or of no agent, is not among them.
#[tokio::test]
async fn the_principals_of_a_session_named_in_full_are_followed_and_no_others() -> Result<()> {
    let t = two().await?;
    let bound = bound_to_session(&t, "zed9:s1").await?;
    assert_eq!(held(&bound).await?, ids(&[]));
    let main = add(&t, "lead-s1", "zed9:s1/main").await?;
    let subagent = add(&t, "impl-s1", "zed9:s1/a1").await?;
    add(&t, "impl-s10", "zed9:s10/main").await?;
    add(&t, "impl-theirs", "yak3:s1/s1").await?;
    ops::ensure_principal(&t.alpha, "tester", "tester", PrincipalKind::Human, None).await?;
    assert_eq!(held(&bound).await?, ids(&[main, subagent]));
    Ok(())
}

/// The same key followed alone holds the principals bound to it under each issuer the node holds,
/// and none of another session of those issuers, nor of no agent.
#[tokio::test]
async fn the_principals_of_a_key_alone_are_followed_under_each_issuer_the_node_holds() -> Result<()> {
    let t = two().await?;
    let main = add(&t, "lead-s1", "zed9:s1/main").await?;
    let theirs = add(&t, "impl-theirs", "yak3:s1/s1").await?;
    let bound = bound_to_session(&t, "s1").await?;
    add(&t, "impl-s10", "zed9:s10/main").await?;
    add(&t, "impl-s2", "yak3:s2/s2").await?;
    ops::ensure_principal(&t.alpha, "tester", "tester", PrincipalKind::Human, None).await?;
    assert_eq!(held(&bound).await?, ids(&[main, theirs]));
    let subagent = add(&t, "impl-s1", "zed9:s1/a1").await?;
    assert_eq!(held(&bound).await?, ids(&[main, theirs, subagent]));
    Ok(())
}
