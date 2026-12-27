//! Routing across the projects of one node (`fwd_core::routing`): a project is a grouping, not a
//! wall (docs/DECISIONS.md, D176), so each rule reads its principals where its subject is, the
//! triage agent of a scope in the scope's project, wherever the record that concerns the scope is;
//! a recipient that a reference leads to in another project is told; and each notification is made
//! in its recipient's project, whose inbox lists it, whichever project's record caused it.

#[path = "common/relation_of_a_word.rs"]
mod relation_of_a_word;

use ankurah::{policy::DEFAULT_CONTEXT, EntityId};
use ankurah_commons::records::CreatedView;
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;
use fwd_core::durable;
use fwd_core::intentions;
use fwd_core::model::*;
use fwd_core::ops::{self, CreateDecision, CreateScope, CreateTask, MessageContext};
use fwd_core::project_graph::ProjectGraph;
use fwd_core::reason;
use fwd_core::routing::{self, Planned};
use fwd_core::rules::{DecisionMove, Verb};
use relation_of_a_word::make_relation;
use serde_json::json;

/// One project's people over the shared store: the person, an implementer and a triage agent that
/// serves the project whole, by the same handles in both projects.
struct People {
    graph: ProjectGraph,
    daniel: EntityId,
    alice: EntityId,
    triage: EntityId,
}

async fn people(graph: ProjectGraph) -> Result<People> {
    let daniel = ops::ensure_principal(&graph, "dnorman", "Daniel", PrincipalKind::Human, None).await?;
    ops::join(&graph, daniel).await?;
    let alice = ops::add_principal(&graph, "impl-alice", Some(AgentRole::Implementer), None, None, None, None).await?;
    let triage = ops::add_principal(
        &graph,
        "triage-bot",
        Some(AgentRole::Triage),
        Some(ops::Serves::ProjectWide),
        None,
        None,
        None,
    )
    .await?;
    Ok(People { graph, daniel, alice, triage })
}

/// alpha and beta over one store in memory.
async fn two() -> Result<(People, People)> {
    let node = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
    let ctx = node.context_async(DEFAULT_CONTEXT).await?;
    let alpha = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "alpha").await?;
    let beta = ProjectGraph::ensure(ctx, uuid::Uuid::new_v4(), "beta").await?;
    Ok((people(alpha).await?, people(beta).await?))
}

async fn task(graph: &ProjectGraph, by: EntityId, title: &str) -> Result<EntityId> {
    ops::create_task(graph, by, CreateTask { title: title.into(), ..Default::default() }).await
}

/// Each plan's recipient and type, sorted.
fn told(planned: &[Planned]) -> Vec<(EntityId, NotificationType)> {
    let mut told: Vec<_> = planned.iter().map(|p| (p.recipient, p.notification_type)).collect();
    told.sort();
    told
}

/// The types of the notifications `who` holds in `graph`'s project's inbox.
async fn inbox(graph: &ProjectGraph, who: EntityId) -> Result<Vec<NotificationType>> {
    Ok(ops::inbox(graph, who, false).await?.iter().map(|n| n.notification_type()).collect::<Result<_, _>>()?)
}

/// A comment on a task of alpha's worked in a scope of beta's reaches the triage agent that serves
/// that scope, read among beta's principals, in beta's inbox, and not alpha's agent that serves
/// alpha whole; a comment on a task of alpha's worked in no scope reaches alpha's.
#[tokio::test]
async fn a_comment_on_a_task_worked_in_another_projects_scope_reaches_that_scopes_triage_agent_there() -> Result<()> {
    let (a, b) = two().await?;
    let scope =
        ops::create_scope(&b.graph, b.daniel, CreateScope { title: "Replication".into(), ..Default::default() })
            .await?;
    let of_scope = ops::add_principal(
        &b.graph,
        "triage-repl",
        Some(AgentRole::Triage),
        Some(ops::Serves::Scope(scope)),
        None,
        None,
        None,
    )
    .await?;
    let worked = task(&a.graph, a.daniel, "Retry on disconnect").await?;
    ops::link(&a.graph, a.daniel, RelationKind::WorkedIn, worked, scope, None, false, json!({})).await?;
    let unscoped = task(&a.graph, a.daniel, "Cap the retry delay").await?;

    let comment = |task: EntityId| {
        let graph = a.graph.clone();
        async move {
            let on = MessageContext { task_id: Some(task), ..Default::default() };
            let id = ops::post_message(&graph, a.daniel, "the backoff doubles", MessagePriority::Next, on).await?;
            routing::plan_for_message(&graph, &graph.get(id).await?).await
        }
    };
    let planned = comment(worked).await?;
    assert_eq!(told(&planned), vec![(of_scope, NotificationType::TaskCommented)]);
    assert_eq!(planned[0].originator["triage_scope_id"], scope.to_base64(), "it triages the scope as its own");
    routing::apply(&a.graph, &planned).await?;
    assert_eq!(inbox(&b.graph, of_scope).await?, vec![NotificationType::TaskCommented], "in beta's inbox");
    assert!(a.graph.all::<NotificationView>().await?.is_empty(), "nothing in alpha's");

    assert_eq!(told(&comment(unscoped).await?), vec![(a.triage, NotificationType::TaskCommented)]);
    Ok(())
}

/// A task of beta's that another project's task depends on, finished in beta, tells the assignee
/// of the dependent in alpha, in alpha's inbox; a dependent nobody holds tells the triage agent of
/// its own project, never beta's.
#[tokio::test]
async fn a_finished_task_tells_whoever_holds_a_dependent_in_another_project_in_its_inbox() -> Result<()> {
    let (a, b) = two().await?;
    let blocker = task(&b.graph, b.daniel, "Ship the connector").await?;
    let held = task(&a.graph, a.daniel, "Use the connector").await?;
    let unheld = task(&a.graph, a.daniel, "Document the connector").await?;
    for dependent in [held, unheld] {
        ops::link(&a.graph, a.daniel, RelationKind::DependsOn, dependent, blocker, None, false, json!({})).await?;
    }
    ops::assign(&a.graph, a.daniel, held, Some(a.alice)).await?;
    ops::transition(&b.graph, b.daniel, blocker, Verb::Done, None).await?;
    let finished: TaskView = b.graph.get(blocker).await?;
    let planned = routing::plan_for_task_status(&b.graph, &finished, TaskStatus::Open, Some(b.daniel)).await?;
    let mut expected = vec![(a.alice, NotificationType::TaskUnblocked), (a.triage, NotificationType::TaskUnblocked)];
    expected.sort();
    assert_eq!(told(&planned), expected);
    routing::apply(&b.graph, &planned).await?;
    assert_eq!(inbox(&a.graph, a.alice).await?, vec![NotificationType::TaskUnblocked]);
    assert_eq!(inbox(&a.graph, a.triage).await?, vec![NotificationType::TaskUnblocked]);
    assert!(b.graph.all::<NotificationView>().await?.is_empty(), "nothing in beta's");
    Ok(())
}

/// A decision of beta's that a task of alpha's cites, repealed in beta, tells the task's author in
/// alpha's inbox, and the sentence that says why names the decision with beta's name, since `D1`
/// in alpha is another decision.
#[tokio::test]
async fn a_repealed_decision_tells_the_author_of_another_projects_citation_naming_its_project() -> Result<()> {
    let (a, b) = two().await?;
    let ruling =
        CreateDecision { title: "Cap retries at 30s".into(), decided_by: Some(b.daniel), ..Default::default() };
    let decision = ops::create_decision(&b.graph, b.daniel, ruling).await?;
    let ours = CreateDecision { title: "Log every retry".into(), decided_by: Some(a.daniel), ..Default::default() };
    ops::create_decision(&a.graph, a.daniel, ours).await?;
    let citing = task(&a.graph, a.alice, "Cap the retry delay").await?;
    ops::cite(&a.graph, a.alice, citing, decision, None).await?;
    ops::move_decision(&b.graph, b.daniel, decision, DecisionMove::Repeal, "the transport retries now").await?;
    let repealed: DecisionView = b.graph.get(decision).await?;
    let planned =
        routing::plan_for_decision_status(&b.graph, &repealed, DecisionStatus::Accepted, Some(b.daniel)).await?;
    assert_eq!(told(&planned), vec![(a.alice, NotificationType::DecisionRepealed)]);
    routing::apply(&b.graph, &planned).await?;
    let held = ops::inbox(&a.graph, a.alice, false).await?;
    assert_eq!(held.len(), 1, "in alpha's inbox");
    let said = reason::plain(&reason::gather(&a.graph, &held[0], Some(a.alice)).await?);
    assert!(said.contains("D1 (Cap retries at 30s) in beta"), "{said}");
    Ok(())
}

/// A message of alpha's that names a principal of beta's, by its id, tells that principal in
/// beta's inbox; the sentence beta's principal reads names alpha's decision that the text cites with
/// alpha's name, never as a bare `D1`, which in beta is another decision.
#[tokio::test]
async fn a_message_that_names_another_projects_principal_tells_it_in_its_inbox() -> Result<()> {
    let (a, b) = two().await?;
    for (graph, by) in [(&a.graph, a.daniel), (&b.graph, b.daniel)] {
        let ruling = CreateDecision { title: "Cap retries at 30s".into(), decided_by: Some(by), ..Default::default() };
        ops::create_decision(graph, by, ruling).await?;
    }
    let ours = ops::decisions(&a.graph).await?[0].0.id();
    let text = format!("does [[{ours}]] hold, [[{}]]?", b.alice);
    let posted = ops::post_message(&a.graph, a.daniel, &text, MessagePriority::Next, MessageContext::default()).await?;
    let planned = routing::plan_for_message(&a.graph, &a.graph.get(posted).await?).await?;
    assert_eq!(told(&planned), vec![(b.alice, NotificationType::Mentioned)]);
    routing::apply(&a.graph, &planned).await?;
    let held = ops::inbox(&b.graph, b.alice, false).await?;
    assert_eq!(held.len(), 1, "in beta's inbox");
    assert!(a.graph.all::<NotificationView>().await?.is_empty(), "nothing in alpha's");
    let said = reason::plain(&reason::gather(&b.graph, &held[0], Some(b.alice)).await?);
    assert!(said.contains("does D1 in alpha hold"), "{said}");
    Ok(())
}

/// A step that alpha adds to a task of beta's tells the task's creator and its assignee, beta's
/// principals, whose checklist it is on, in beta's inboxes.
#[tokio::test]
async fn a_step_added_to_another_projects_task_tells_its_creator_and_assignee_there() -> Result<()> {
    let (a, b) = two().await?;
    let theirs = task(&b.graph, b.daniel, "Review: the retry loop").await?;
    ops::assign(&b.graph, b.daniel, theirs, Some(b.alice)).await?;
    let step = ops::add_step(&a.graph, a.alice, theirs, EntityId::random()).await?;
    let planned = routing::plan_for_relation(&a.graph, &a.graph.relation(step).await?).await?;
    let mut expected = vec![(b.daniel, NotificationType::StepAdded), (b.alice, NotificationType::StepAdded)];
    expected.sort();
    assert_eq!(told(&planned), expected);
    routing::apply(&a.graph, &planned).await?;
    for who in [b.daniel, b.alice] {
        assert_eq!(inbox(&b.graph, who).await?, vec![NotificationType::StepAdded], "in beta's inbox");
    }
    assert!(a.graph.all::<NotificationView>().await?.is_empty(), "nothing in alpha's");
    Ok(())
}

/// An intention of alpha's in the person's words, which impl-alice wrote down for them and which is
/// assigned to impl-alice in alpha and in beta.
async fn held_in_both(a: &People, b: &People) -> Result<(PlacementView, intentions::IntentionParts)> {
    let words = "The list stays where I left it.".to_string();
    let it = intentions::create(&a.graph, a.alice, "Readers keep their place", words, Some(a.daniel)).await?;
    intentions::assign(&a.graph, a.alice, &it, a.alice).await?;
    intentions::assign(&b.graph, b.alice, &it, b.alice).await?;
    Ok(it)
}

/// What routing plans for the message `id`, of `graph`'s project.
async fn plan(graph: &ProjectGraph, id: EntityId) -> Result<Vec<Planned>> {
    routing::plan_for_message(graph, &graph.get(id).await?).await
}

/// `by`'s response to the intention `it`, a comment on it in alpha, where it is placed, and what
/// routing plans for it.
async fn respond(
    a: &People,
    by: EntityId,
    it: &(PlacementView, intentions::IntentionParts),
    text: &str,
) -> Result<(EntityId, Vec<Planned>)> {
    let made = intentions::respond(&a.graph, by, it, text).await?;
    Ok((made, plan(&a.graph, made).await?))
}

/// `by`'s message in `graph`, about what `about` says.
async fn post(graph: &ProjectGraph, by: EntityId, text: &str, about: MessageContext) -> Result<EntityId> {
    ops::post_message(graph, by, text, MessagePriority::Next, about).await
}

/// A comment on an intention of alpha's reaches each principal it is assigned to, in whichever
/// project each is, in that project's inbox, saying it is assigned to them; and whoever's words it
/// is in, so that the person hears what an agent says of their intention; never its author.
#[tokio::test]
async fn a_comment_on_an_intention_reaches_its_holders_where_they_are_and_its_speaker() -> Result<()> {
    let (a, b) = two().await?;
    let it = held_in_both(&a, &b).await?;
    let (_, planned) = respond(&a, a.daniel, &it, "Only on the list page.").await?;
    let mut holders =
        vec![(a.alice, NotificationType::IntentionCommented), (b.alice, NotificationType::IntentionCommented)];
    holders.sort();
    assert_eq!(told(&planned), holders, "the person, its speaker, wrote it");
    assert!(planned.iter().all(|p| p.originator["why"] == "intention_holder"), "{planned:?}");
    routing::apply(&a.graph, &planned).await?;
    let held = ops::inbox(&b.graph, b.alice, false).await?;
    assert_eq!(held.len(), 1, "in beta's inbox");
    let said = reason::plain(&reason::gather(&b.graph, &held[0], Some(b.alice)).await?);
    let short: String = held[0].id().to_base64().chars().take(8).collect();
    assert_eq!(
        said,
        format!("dnorman in alpha commented on the intention Readers keep their place in alpha, which is assigned to you; reply with fwd reply {short}")
    );

    let (_, planned) = respond(&a, a.alice, &it, "Scrolled lists too?").await?;
    let mut expected =
        vec![(a.daniel, NotificationType::IntentionCommented), (b.alice, NotificationType::IntentionCommented)];
    expected.sort();
    assert_eq!(told(&planned), expected, "not impl-alice in alpha, who wrote it");
    let to_daniel = planned.iter().find(|p| p.recipient == a.daniel).expect("the person is told");
    assert_eq!(to_daniel.originator["why"], "intention_speaker");
    routing::apply(&a.graph, &planned).await?;
    let held = ops::inbox(&a.graph, a.daniel, false).await?;
    let said = reason::plain(&reason::gather(&a.graph, &held[0], None).await?);
    assert_eq!(said, "impl-alice commented on the intention Readers keep their place, which is in your words");
    Ok(())
}

/// A comment is joined to its intention by an accepted `concerns` relation, written with it by its
/// author at the moment it was written, which tells no one: each holder hears of the comment once,
/// through the comment. A reply in its thread carries no relation of its own and is routed through
/// the thread's first message: it reaches the person whose comment it answers as a reply, and the
/// intention's other holder as a reply on it, once each.
#[tokio::test]
async fn a_comment_is_joined_to_its_intention_by_a_relation_that_tells_no_one_and_its_thread_follows_it() -> Result<()>
{
    let (a, b) = two().await?;
    let it = held_in_both(&a, &b).await?;
    let (comment, _) = respond(&a, a.daniel, &it, "Only on the list page.").await?;
    let [joined] = &ops::relations_from(&a.graph, comment, Some(RelationKind::Concerns)).await?[..] else {
        panic!("one relation joins the comment to its intention")
    };
    let (_, written): (PlacementView, CreatedView) = a.graph.get(comment).await?;
    assert_eq!(
        (joined.to_id()?, joined.status()?, joined.created_by()?.id()?, joined.created()?),
        (it.0.id(), RelationStatus::Accepted, a.daniel, written.created()?.unix_millis()),
        "written with the comment, by its author"
    );
    assert!(routing::plan_for_relation(&a.graph, joined).await?.is_empty(), "the relation tells no one");

    let answering = MessageContext { reply_to: Some(comment), ..Default::default() };
    let reply = post(&a.graph, a.alice, "Then the search page keeps its own.", answering).await?;
    assert!(ops::relations_from(&a.graph, reply, Some(RelationKind::Concerns)).await?.is_empty());
    let planned = plan(&a.graph, reply).await?;
    let mut expected = vec![(a.daniel, NotificationType::Replied), (b.alice, NotificationType::IntentionCommented)];
    expected.sort();
    assert_eq!(told(&planned), expected, "once each");
    routing::apply(&a.graph, &planned).await?;
    let held = ops::inbox(&b.graph, b.alice, false).await?;
    let said = reason::plain(&reason::gather(&b.graph, &held[0], None).await?);
    assert!(said.starts_with("impl-alice in alpha replied on the intention Readers keep their place"), "{said}");
    Ok(())
}

/// A comment on an intention addressed to someone reaches its addressee alone, as any question
/// does; and a thread's first message linked to an intention after it was written (`fwd link
/// <message> concerns <intention>`) joins its thread to the intention, so a reply in it reaches the
/// intention's holders, while a reply linked to one concerns that reply alone: a later reply that
/// answers it reaches no holder who is not told for another reason.
#[tokio::test]
async fn an_addressed_comment_tells_its_addressee_alone_and_a_link_joins_a_thread_at_its_first_message() -> Result<()> {
    let (a, b) = two().await?;
    let it = held_in_both(&a, &b).await?;
    let link = |message: EntityId| {
        let graph = a.graph.clone();
        let (by, intention) = (a.daniel, it.0.id());
        async move { ops::link(&graph, by, RelationKind::Concerns, message, intention, None, false, json!({})).await }
    };
    let asking = MessageContext { to: Some(b.alice.to_base64()), ..Default::default() };
    let question = post(&a.graph, a.daniel, "Does beta keep its place too?", asking).await?;
    link(question).await?;
    assert_eq!(told(&plan(&a.graph, question).await?), vec![(b.alice, NotificationType::QuestionAsked)]);

    let note = post(&a.graph, a.daniel, "The list page first.", MessageContext::default()).await?;
    link(note).await?;
    let answering = MessageContext { reply_to: Some(note), ..Default::default() };
    let reply = post(&a.graph, a.alice, "Started on it.", answering).await?;
    let mut expected = vec![(a.daniel, NotificationType::Replied), (b.alice, NotificationType::IntentionCommented)];
    expected.sort();
    assert_eq!(told(&plan(&a.graph, reply).await?), expected);

    let root = post(&a.graph, a.daniel, "The search page next.", MessageContext::default()).await?;
    let answering = MessageContext { reply_to: Some(root), ..Default::default() };
    let linked_reply = post(&a.graph, a.alice, "It keeps its place as the list does.", answering).await?;
    link(linked_reply).await?;
    let answering = MessageContext { reply_to: Some(linked_reply), ..Default::default() };
    let later = post(&a.graph, a.daniel, "Good.", answering).await?;
    assert_eq!(
        told(&plan(&a.graph, later).await?),
        vec![(a.alice, NotificationType::Replied)],
        "impl-alice in alpha as the writer of the message it answers, and impl-alice in beta not at all"
    );
    Ok(())
}

/// A proposed relation of a kind this build does not know tells no one, and is no error; one with no kind
/// is one.
#[tokio::test]
async fn a_proposed_relation_of_an_unknown_kind_tells_no_one() -> Result<()> {
    let (a, _) = two().await?;
    let ends = (task(&a.graph, a.daniel, "Name the kinds").await?, task(&a.graph, a.daniel, "Pick the store").await?);
    let plan = |word: Option<&'static str>| {
        let graph = a.graph.clone();
        async move {
            let relation = make_relation(&graph, a.daniel, word, ends, RelationStatus::Proposed).await?;
            routing::plan_for_relation(&graph, &graph.relation(relation).await?).await
        }
    };
    assert_eq!(told(&plan(Some("relates_to")).await?), [(a.triage, NotificationType::TaskProposed)]);
    assert!(plan(Some("seconded_by")).await?.is_empty());
    assert!(plan(None).await.is_err());
    Ok(())
}

/// A relation whose status is missing is broken: routing it is an error, of a kind this build does not know
/// too.
#[tokio::test]
async fn a_relation_without_a_status_is_an_error_whether_or_not_its_kind_is_known() -> Result<()> {
    let (a, _) = two().await?;
    let ends = (task(&a.graph, a.daniel, "Name the kinds").await?, task(&a.graph, a.daniel, "Pick the store").await?);
    for word in ["relates_to", "seconded_by"] {
        let relation = make_relation(&a.graph, a.daniel, Some(word), ends, None::<RelationStatus>).await?;
        let planned = routing::plan_for_relation(&a.graph, &a.graph.relation(relation).await?).await;
        assert!(planned.is_err(), "{word}");
    }
    Ok(())
}

/// A new task that holds a relation of a kind this build does not know tells everyone it would without it:
/// the triage agent of its proposal, and the author of the message it was discovered from.
#[tokio::test]
async fn a_new_task_with_a_relation_of_an_unknown_kind_still_tells_whom_it_concerns() -> Result<()> {
    let (a, _) = two().await?;
    let note = post(&a.graph, a.daniel, "The kinds have no names.", MessageContext::default()).await?;
    let spec = CreateTask { title: "Name the kinds".into(), propose: true, from: Some(note), ..Default::default() };
    let filed = ops::create_task(&a.graph, a.alice, spec).await?;
    make_relation(&a.graph, a.alice, Some("seconded_by"), (filed, note), RelationStatus::Proposed).await?;
    let planned = routing::plan_for_task_created(&a.graph, &a.graph.get(filed).await?).await?;
    let mut expected = vec![(a.triage, NotificationType::TaskProposed), (a.daniel, NotificationType::TaskCreated)];
    expected.sort();
    assert_eq!(told(&planned), expected);
    Ok(())
}
