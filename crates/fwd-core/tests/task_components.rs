//! A task as one entity of seven components: fwd's own `Task`, which names its project, and the
//! Commons' that every task carries beside it (`fwd_core::model::TaskParts`). A read of the whole task
//! finds only one that carries them all, and says nothing of any other, so a task that was given
//! nothing but its title is made with each of them all the same, and each of the five reads finds it: a
//! list of its project's, a read by its id, one followed from another project, a live query, and the
//! live read of the records a page names. Each field an amend gives lands in the component that holds
//! it, and says when the task changed; a new why or done-when and an addition to it given together are
//! both kept. A task of another project is neither made nor changed. The
//! lists of tasks end on the id, since a store hands them out in no order.

#[path = "common/two.rs"]
mod two;

use ankurah::changes::ChangeSet;
use ankurah::property::{Json, Ref};
use ankurah::signals::{Peek, Subscribe};
use ankurah::{Context, EntityId, LiveQuery};
use ankurah_commons::records::{AcceptanceCriteria, Description, Labels, Priority, Reason, Title};
use anyhow::Result;
use fwd_core::model::{AgentRole, PrincipalKind, Task, TaskParts, TaskStatus, TaskView};
use fwd_core::ops::{self, Amend, CreateTask};
use fwd_core::project_graph::{Followed, ProjectGraph, ProjectGraphError};
use fwd_core::working_set::{self, Extent, Holder, SectionKind};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::time::Duration;
use tokio::sync::mpsc;
use two::two;

/// A task as a read takes it whole: fwd's own view beside the views every task carries.
type Whole = (TaskView, TaskParts);

/// A task given a title and nothing else.
fn titled(title: &str) -> CreateTask {
    CreateTask { title: title.into(), ..Default::default() }
}

/// What the Commons' components of `task` hold, each read by itself: its title, its what, its why, its
/// done-when, its priority and its labels.
async fn said(node: &Context, task: EntityId) -> Result<[Value; 6]> {
    let labels = node.get::<Labels>(task).await?.labels()?;
    Ok([
        json!(node.get::<Title>(task).await?.title()?),
        json!(ops::text(node.get::<Description>(task).await?.description())?),
        json!(ops::text(node.get::<Reason>(task).await?.reason())?),
        json!(ops::text(node.get::<AcceptanceCriteria>(task).await?.criteria())?),
        json!(node.get::<Priority>(task).await?.priority()?),
        labels.into(),
    ])
}

/// The ids of the tasks `query` holds now.
fn held(query: &LiveQuery<Whole>) -> BTreeSet<EntityId> {
    query.peek().iter().map(|(task, _)| task.id()).collect()
}

/// A task given nothing but its title, and one given everything, are each found by the five reads, the
/// live query under the selections a page opens it with, every task of the project and the wallboard's by
/// their statuses, on hold among them; and as many tasks are found whole as by fwd's own component, which
/// every task carries by being one.
#[tokio::test]
async fn a_task_is_found_by_the_five_reads_whatever_it_leaves_out() -> Result<()> {
    let t = two().await?;
    let bare = ops::create_task(&t.alpha, t.ines, titled("Cap the backoff")).await?;
    let given = CreateTask {
        what: "Double the delay up to 30s.".into(),
        why: "Laptops drop.".into(),
        done_when: "A dropped laptop rejoins.".into(),
        priority: Some(1),
        labels: vec!["bug".into()],
        ..titled("Retry on disconnect")
    };
    let given = ops::create_task(&t.alpha, t.ines, given).await?;
    ops::hold(&t.alpha, t.ines, given, "waits for the review").await?;
    let theirs = ops::create_task(&t.beta, t.omar, titled("Cap the backoff")).await?;
    let nothing_said = [json!("Cap the backoff"), json!(""), json!(""), json!(""), Value::Null, json!([])];
    assert_eq!(said(&t.node, bare).await?, nothing_said);

    let both = BTreeSet::from([bare, given]);
    let listed: Vec<Whole> = t.alpha.all().await?;
    assert_eq!(listed.iter().map(|(task, _)| task.id()).collect::<BTreeSet<_>>(), both, "listed");
    assert_eq!(listed.len(), t.alpha.all::<TaskView>().await?.len(), "as many as by fwd's own component");
    let selected: Vec<Whole> = t.alpha.fetch("status = 'open' AND priority IS NULL").await?;
    assert_eq!(selected.iter().map(|(task, _)| task.id()).collect::<Vec<_>>(), [bare], "selected");
    let (_, (title, ..)): Whole = t.alpha.get(bare).await?;
    assert_eq!(title.title()?, "Cap the backoff", "read by its id");
    let followed = t.beta.follow::<Whole>(bare).await?;
    assert!(matches!(followed, Followed::Held { record, .. } if record == bare), "followed from beta");

    let wallboard = |statuses: &str| t.alpha.query::<Whole>(format!("created > 0 AND ({statuses})").as_str());
    for (query, tasks) in [
        (t.alpha.query_all::<Whole>()?, both),
        (wallboard("status = 'open' OR status = 'in_progress'")?, BTreeSet::from([bare])),
        (wallboard("status = 'on_hold'")?, BTreeSet::from([given])),
    ] {
        query.wait_initialized().await?;
        assert_eq!(held(&query), tasks, "held by the project's live query, and not beta's");
    }
    let named = t.alpha.follow_live::<Whole>(&BTreeSet::from([theirs]))?;
    named.live().wait_initialized().await?;
    assert_eq!(held(named.live()), BTreeSet::from([theirs]), "held by the live read of the records a page names");
    Ok(())
}

/// The live read of the records a page names holds a task of another project whole: it hears an edit of
/// a component that names no project, and gives the task up once the page no longer names it.
#[tokio::test]
async fn a_page_that_names_another_projects_task_hears_its_title_change_and_gives_it_up() -> Result<()> {
    let t = two().await?;
    let theirs = ops::create_task(&t.beta, t.omar, titled("Cap the backoff")).await?;
    let ours = ops::create_task(&t.alpha, t.ines, titled("Retry on disconnect")).await?;
    let named = t.alpha.follow_live::<Whole>(&BTreeSet::from([theirs]))?;
    named.live().wait_initialized().await?;
    let (tx, mut heard) = mpsc::unbounded_channel();
    let _hearing = named.live().subscribe(move |changes: ChangeSet<Whole>| {
        for (task, (title, ..)) in changes.updated() {
            let _ = tx.send((task.id(), title.title().unwrap_or_default()));
        }
    });

    // The title alone, with no change to fwd's own component beside it.
    let (task, _): Whole = t.beta.get(theirs).await?;
    let trx = t.beta.begin();
    trx.edit_part::<Title>(&task).await?.title()?.set(&"Cap the backoff at 30s".to_string())?;
    trx.commit().await?;
    // The minute only detects a change that never comes.
    let change = tokio::time::timeout(Duration::from_secs(60), heard.recv()).await?;
    assert_eq!(change, Some((theirs, "Cap the backoff at 30s".to_string())));

    named.follow_ids(&BTreeSet::from([ours]))?;
    named.live().wait_initialized().await?;
    assert_eq!(held(named.live()), BTreeSet::from([ours]), "given up with its id");
    Ok(())
}

/// One project's transaction neither makes a task that names another project nor changes a component of
/// that project's task, and one dropped after such a refusal, as a command's is, leaves nothing it had
/// staged: not the task it made, nor its changes to two components of its own project's task.
#[tokio::test]
async fn a_task_of_another_project_is_neither_made_nor_changed_and_the_transaction_leaves_nothing() -> Result<()> {
    let t = two().await?;
    let ours = ops::create_task(&t.alpha, t.ines, titled("Cap the backoff")).await?;
    let theirs = ops::create_task(&t.beta, t.omar, titled("Retry on disconnect")).await?;
    let naming = |graph: &ProjectGraph, by: EntityId| {
        (
            Task {
                project: graph.project(),
                status: TaskStatus::Open,
                assignee: None,
                needs_review: false,
                not_before: None,
                context: Json::new(json!({})),
                created_by: Ref::new(by),
                created: 1,
                updated: 1,
                closed: None,
                closed_reason: None,
            },
            Title { title: "Never made".into() },
            Description { description: String::new() },
            Reason { reason: String::new() },
            AcceptanceCriteria { criteria: String::new() },
            Priority { priority: None },
            Labels { labels: Json::new(json!([])) },
        )
    };
    let (our_task, _): Whole = t.alpha.get(ours).await?;
    let (their_task, _): Whole = t.beta.get(theirs).await?;

    let trx = t.alpha.begin();
    let refused = trx.create(&naming(&t.beta, t.omar)).await.map(|_| ()).expect_err("it names beta");
    assert!(
        matches!(refused, ProjectGraphError::OtherProject { named, .. } if named == t.beta.record()),
        "{refused:?}"
    );
    trx.create(&naming(&t.alpha, t.ines)).await?;
    trx.edit_part::<Title>(&our_task).await?.title()?.set(&"Retitled".to_string())?;
    trx.edit_part::<Priority>(&our_task).await?.priority()?.set(&Some(0))?;
    let refused = trx.edit_part::<Title>(&their_task).await.map(|_| ()).expect_err("beta's task");
    assert!(matches!(refused, ProjectGraphError::OfAnotherProject { record, .. } if record == theirs), "{refused:?}");
    drop(trx);

    let of = async |graph: &ProjectGraph| -> Result<Vec<EntityId>> {
        Ok(graph.all::<TaskView>().await?.iter().map(|task| task.id()).collect())
    };
    assert_eq!((of(&t.alpha).await?, of(&t.beta).await?), (vec![ours], vec![theirs]), "no task was made");
    let kept = |said: [Value; 6]| (said[0].clone(), said[4].clone());
    assert_eq!(kept(said(&t.node, ours).await?), (json!("Cap the backoff"), Value::Null));
    assert_eq!(kept(said(&t.node, theirs).await?), (json!("Retry on disconnect"), Value::Null));
    Ok(())
}

/// Each field an amend gives is changed in the component that holds it and in no other, and each by
/// itself says, on fwd's own component, when the task changed.
#[tokio::test]
async fn each_field_of_an_amend_lands_in_its_component_and_says_when_the_task_changed() -> Result<()> {
    let t = two().await?;
    let task = ops::create_task(&t.alpha, t.ines, titled("Cap the backoff")).await?;
    let text = |text: &str| Some(text.to_string());
    let amends = [
        (0, json!("Cap the retry"), Amend { title: text("Cap the retry"), ..Default::default() }),
        (1, json!("Up to 30s."), Amend { what: text("Up to 30s."), ..Default::default() }),
        (2, json!("Laptops drop."), Amend { why: text("Laptops drop."), ..Default::default() }),
        (3, json!("One rejoins."), Amend { done_when: text("One rejoins."), ..Default::default() }),
        (4, json!(2), Amend { priority: Some(Some(2)), ..Default::default() }),
        (5, json!(["bug"]), Amend { label: vec!["bug".into()], ..Default::default() }),
        (4, Value::Null, Amend { priority: Some(None), ..Default::default() }),
        (5, json!([]), Amend { unlabel: vec!["bug".into()], ..Default::default() }),
    ];
    for (component, value, amend) in amends {
        let mut expected = said(&t.node, task).await?;
        expected[component] = value;
        let before = t.alpha.get::<TaskView>(task).await?.updated()?;
        tokio::time::sleep(Duration::from_millis(5)).await;
        ops::amend(&t.alpha, task, amend.clone()).await?;
        assert_eq!(said(&t.node, task).await?, expected, "{amend:?}");
        assert!(t.alpha.get::<TaskView>(task).await?.updated()? > before, "{amend:?} says when the task changed");
    }
    Ok(())
}

/// What is appended to a why or a done-when that is empty is all of it: the empty text, which a task
/// made without one stores and which reads as missing, is no paragraph before it and no failed read.
#[tokio::test]
async fn what_is_appended_to_an_empty_text_is_the_whole_text() -> Result<()> {
    let t = two().await?;
    let task = ops::create_task(&t.alpha, t.ines, titled("Cap the backoff")).await?;
    let append = |why: &str, done_when: &str| Amend {
        why_append: Some(why.into()),
        done_when_append: Some(done_when.into()),
        ..Default::default()
    };
    ops::amend(&t.alpha, task, append("Laptops drop.", "One rejoins.")).await?;
    let [_, _, why, done_when, ..] = said(&t.node, task).await?;
    assert_eq!((why, done_when), (json!("Laptops drop."), json!("One rejoins.")));
    ops::amend(&t.alpha, task, append("Phones too.", "Within 5s.")).await?;
    let [_, _, why, done_when, ..] = said(&t.node, task).await?;
    assert_eq!((why, done_when), (json!("Laptops drop.\n\nPhones too."), json!("One rejoins.\n\nWithin 5s.")));
    Ok(())
}

/// A new why given together with an addition to it is the new text with the addition after it, neither the
/// one alone nor the addition after the text the new one replaces; and so is a done-when.
#[tokio::test]
async fn a_new_text_and_an_addition_given_together_are_both_kept() -> Result<()> {
    let t = two().await?;
    let made =
        CreateTask { why: "Laptops drop.".into(), done_when: "One rejoins.".into(), ..titled("Cap the backoff") };
    let task = ops::create_task(&t.alpha, t.ines, made).await?;
    let amend = Amend {
        why: Some("The battery drains.".into()),
        why_append: Some("Phones too.".into()),
        done_when: Some("Each rejoins.".into()),
        done_when_append: Some("Within 5s.".into()),
        ..Default::default()
    };
    ops::amend(&t.alpha, task, amend).await?;
    let [_, _, why, done_when, ..] = said(&t.node, task).await?;
    assert_eq!((why, done_when), (json!("The battery drains.\n\nPhones too."), json!("Each rejoins.\n\nWithin 5s.")));
    Ok(())
}

/// The ready tasks, and the tasks an agent is assigned, come by their priority and then by their age,
/// and those alike in both by their ids, whichever was made first.
#[tokio::test]
async fn the_ready_tasks_and_an_agents_assigned_ones_alike_in_the_rest_come_by_their_ids() -> Result<()> {
    let t = two().await?;
    let agent =
        ops::ensure_principal(&t.alpha, "impl-sam", "Sam", PrincipalKind::Agent, Some(AgentRole::Implementer)).await?;
    let at = |n: i64| 1_790_000_000_000 + n;
    let made = async |priority: Option<i64>, created: i64| -> Result<EntityId> {
        let task = ops::create_task(&t.alpha, t.ines, CreateTask { priority, ..titled("Cap the backoff") }).await?;
        ops::assign(&t.alpha, t.ines, task, Some(agent)).await?;
        let trx = t.alpha.begin();
        trx.edit(&t.alpha.get::<TaskView>(task).await?)?.created()?.set(&created)?;
        trx.commit().await?;
        Ok(task)
    };
    let unranked = made(None, at(0)).await?;
    let later = made(Some(1), at(9)).await?;
    // As many as it takes for their ids to come in another order than the ids' texts, by which SQLite's
    // engine happens to hand tasks out: a list that left the tie to the store would then show it.
    let mut alike: Vec<EntityId> = Vec::new();
    while alike.len() < 6 || alike.is_sorted_by_key(|id| id.to_base64()) {
        alike.push(made(Some(1), at(1)).await?);
        alike.sort();
    }
    let expected = [alike, vec![later, unranked]].concat();

    let ready = ops::ready_tasks(&t.alpha, Some(agent)).await?;
    assert_eq!(ready.iter().map(|(task, _)| task.id()).collect::<Vec<_>>(), expected, "ready");
    let extent =
        Extent { sections: vec![SectionKind::Assigned], ready_in: None, ready: 0, unread: 0, hold_reasons: false };
    let held = working_set::read(&t.alpha, Holder::Principal(agent), &extent).await?;
    let assigned: Vec<EntityId> = held[0].sections[0].records.iter().map(|r| r.id).collect();
    assert_eq!(assigned, expected, "assigned");
    Ok(())
}
