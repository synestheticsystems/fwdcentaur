//! A task moved to another project (`task_move`): it takes with it everything that belongs to it
//! and nothing else, every relation staying with its `from` end's project, every connection it has
//! is found from both ends afterwards, the principals it names stay the ones they were, the ids it
//! and its messages had still find them, a move stopped partway finishes when run again, a task
//! there already keeps its scopes, a move refused before it begins writes nothing, and each project's
//! lists and live queries see the task leave and arrive. What is written about a task while it moves
//! goes with it, but for a relation of a kind this build does not know, which stays where it is and
//! fails the move.

#[path = "common/message.rs"]
mod message;
#[path = "common/peers.rs"]
mod peers;
#[path = "common/relation_of_a_word.rs"]
mod relation_of_a_word;

use ankurah::changes::{ChangeSet, ItemChange};
use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::proto::{NodeMessage, NodeRequestBody};
use ankurah::signals::Subscribe;
use ankurah::{Context, EntityId, LiveQuery, Ref, View};
use ankurah_commons::messaging::Message;
use ankurah_commons::records::CreatedView;
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::{Context as _, Result};
use fwd_core::durable;
use fwd_core::messages::MessageParts;
use fwd_core::model::*;
use fwd_core::ops::{self, CreateDecision, CreateScope, CreateTask, MessageContext};
use fwd_core::project::Paths;
use fwd_core::project_graph::{InProjectView, ProjectGraph, Whose};
use fwd_core::rules::{NotReadyReason, Readiness, Verb};
use fwd_core::task_move::{self, Brought, Destination, MoveLock, Moved, Refused};
use message::by_hand;
use relation_of_a_word::make_relation;
use serde_json::json;
use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;
use tokio::sync::mpsc;

/// alpha, where the tasks are filed, and beta, where they move, over one store: the person and an
/// implementer in each, alpha's scope `Inbox` and beta's active scope `Commons`; and the folders
/// that hold the node's move lock.
struct Two {
    _folders: tempfile::TempDir,
    paths: Paths,
    node: Context,
    alpha: ProjectGraph,
    beta: ProjectGraph,
    daniel: EntityId,
    alice: EntityId,
    their_daniel: EntityId,
    inbox: EntityId,
    commons: EntityId,
}

async fn two() -> Result<Two> {
    let node = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
    let ctx = node.context_async(DEFAULT_CONTEXT).await?;
    let alpha = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "alpha").await?;
    let beta = ProjectGraph::ensure(ctx.clone(), uuid::Uuid::new_v4(), "beta").await?;
    let daniel = ops::ensure_principal(&alpha, "dnorman", "Daniel", PrincipalKind::Human, None).await?;
    let alice = ops::add_principal(&alpha, "impl-alice", Some(AgentRole::Implementer), None, None, None, None).await?;
    let their_daniel = ops::ensure_principal(&beta, "dnorman", "Daniel", PrincipalKind::Human, None).await?;
    let scope = |title: &str| CreateScope { title: title.into(), ..Default::default() };
    let inbox = ops::create_scope(&alpha, daniel, scope("Inbox")).await?;
    let commons = ops::create_scope(&beta, their_daniel, scope("Commons")).await?;
    let folders = tempfile::tempdir()?;
    let paths = Paths { runtime_dir: folders.path().join("run"), data_dir: folders.path().join("data") };
    paths.ensure()?;
    Ok(Two { _folders: folders, paths, node: ctx, alpha, beta, daniel, alice, their_daniel, inbox, commons })
}

async fn task(graph: &ProjectGraph, by: EntityId, title: &str) -> Result<EntityId> {
    ops::create_task(graph, by, CreateTask { title: title.into(), ..Default::default() }).await
}

/// Beta, into its scope `Commons`, as `fwd task move --to beta --to-scope Commons` names it.
async fn to_beta(t: &Two) -> Result<Destination> {
    Destination::named(&t.alpha, "beta", Some("Commons")).await
}

/// Moves `tasks` to `to` as `fwd task move` does: placed under the node's move lock, and made from
/// `graph`, the project it runs in, by `by`, its principal there.
async fn moving(
    t: &Two,
    graph: &ProjectGraph,
    by: EntityId,
    tasks: &[EntityId],
    to: Destination,
    note: Option<&str>,
) -> Result<Vec<Moved>> {
    let lock = MoveLock::take(&t.paths, || panic!("no other move holds the lock")).await?;
    task_move::place(graph, tasks, to, lock).await?.make(graph, by, note).await
}

/// A former id of `record`, kept in `graph`'s project, as the renumbering of a store writes one.
async fn renumbered(graph: &ProjectGraph, record: EntityId) -> Result<String> {
    let former = EntityId::random().to_base64();
    let trx = graph.begin();
    trx.create(&FormerId { project: graph.project(), former: former.clone(), record }).await?;
    trx.commit().await?;
    Ok(former)
}

/// The project `record` is in, by name.
async fn project_of<V: InProjectView>(t: &Two, record: EntityId) -> Result<&'static str> {
    let view = t.node.get::<V::Model>(record).await?;
    Ok(match view.project_id()? {
        p if p == t.alpha.record() => "alpha",
        p if p == t.beta.record() => "beta",
        _ => "another",
    })
}

/// Moves `record` into `graph`'s project with an ordinary write through the node, as a move
/// interrupted after it would have left it.
async fn put<V: InProjectView>(t: &Two, graph: &ProjectGraph, record: EntityId) -> Result<()> {
    let trx = t.node.begin();
    let view = t.node.get::<V::Model>(record).await?;
    V::name_project(&*trx.edit::<V::Model>(view.entity())?, &graph.project())?;
    trx.commit().await?;
    Ok(())
}

/// What alpha holds of a task filed there with something of every kind that belongs to it, and
/// beside it what stays: a comment that names alice and her reply, and a reply that names its thread
/// alone, as one written before replies took their thread's subject does; the scope `Inbox`; a
/// dependency on a task that stays and a dependent that stays; a citation of alpha's decision;
/// two steps, a task, whose `step_of` is that task's, and a note written about the task, whose
/// `step_of` is the note's; a former id of the task and of the comment; and a notification about
/// the task in alice's inbox.
struct Filed {
    task: EntityId,
    comment: EntityId,
    reply: EntityId,
    reply_of_the_thread_alone: EntityId,
    mention: EntityId,
    prerequisite: EntityId,
    depends_on: EntityId,
    dependent: EntityId,
    depended_on_by: EntityId,
    decision: EntityId,
    cites: EntityId,
    step_task: EntityId,
    step_note: EntityId,
    steps: [EntityId; 2],
    in_inbox: EntityId,
    former_task: String,
    former_comment: String,
    notification: EntityId,
}

/// A reply by `by` to the message `opening`, which opens a thread, that names its thread and not the task
/// the thread is about.
async fn replied_in_the_thread_alone(
    graph: &ProjectGraph,
    by: EntityId,
    opening: EntityId,
    text: &str,
) -> Result<EntityId> {
    let (placement, said, created, routing) = by_hand(graph.project(), by, fwd_core::now_ms(), text);
    let said = Message { reply_to: Some(Ref::new(opening)), thread: Some(Ref::new(opening)), ..said };
    let trx = graph.begin();
    let reply = trx.create(&(placement, said, created, routing)).await?.0.id();
    trx.commit().await?;
    Ok(reply)
}

async fn filed(t: &Two) -> Result<Filed> {
    let (alpha, daniel, alice) = (&t.alpha, t.daniel, t.alice);
    let prerequisite = task(alpha, daniel, "Pick the store").await?;
    let spec = CreateTask {
        title: "Write the catalog".into(),
        what: "the ontology's catalog".into(),
        priority: Some(1),
        labels: vec!["feature".into()],
        needs_review: true,
        after: vec![prerequisite],
        scope: Some(t.inbox),
        ..Default::default()
    };
    let moving = ops::create_task(alpha, daniel, spec).await?;
    ops::assign(alpha, daniel, moving, Some(alice)).await?;
    let on_it = MessageContext { task_id: Some(moving), ..Default::default() };
    let comment =
        ops::post_message(alpha, daniel, "@impl-alice, the catalog first", MessagePriority::Next, on_it).await?;
    let answer = MessageContext { reply_to: Some(comment), ..Default::default() };
    let reply = ops::post_message(alpha, alice, "on it", MessagePriority::Next, answer).await?;
    let reply_of_the_thread_alone = replied_in_the_thread_alone(alpha, alice, comment, "half done").await?;
    let mention = ops::relations_from(alpha, comment, Some(RelationKind::Mention)).await?[0].id();
    let depends_on = ops::relations_from(alpha, moving, Some(RelationKind::DependsOn)).await?[0].id();
    let spec = CreateTask { title: "Publish the catalog".into(), after: vec![moving], ..Default::default() };
    let dependent = ops::create_task(alpha, daniel, spec).await?;
    let depended_on_by = ops::relations_from(alpha, dependent, Some(RelationKind::DependsOn)).await?[0].id();
    let ruling = CreateDecision { title: "One catalog".into(), decided_by: Some(daniel), ..Default::default() };
    let decision = ops::create_decision(alpha, daniel, ruling).await?;
    let cites = ops::cite(alpha, daniel, moving, decision, None).await?;
    let step_task = task(alpha, daniel, "Name the kinds").await?;
    let about_it = MessageContext { task_id: Some(moving), ..Default::default() };
    let step_note = ops::post_message(alpha, daniel, "read the old notes", MessagePriority::Later, about_it).await?;
    let steps = [
        ops::add_step(alpha, daniel, moving, step_task).await?,
        ops::add_step(alpha, daniel, moving, step_note).await?,
    ];
    let in_inbox = ops::relations_from(alpha, moving, Some(RelationKind::WorkedIn)).await?[0].id();
    let former_task = renumbered(alpha, moving).await?;
    let former_comment = renumbered(alpha, comment).await?;
    let target = json!({"type": "Task", "id": moving.to_base64()});
    let notification = ops::create_notification(
        alpha,
        alice,
        NotificationType::TaskAssigned,
        MessagePriority::Next,
        target,
        json!({}),
    )
    .await?;
    Ok(Filed {
        task: moving,
        comment,
        reply,
        reply_of_the_thread_alone,
        mention,
        prerequisite,
        depends_on,
        dependent,
        depended_on_by,
        decision,
        cites,
        step_task,
        step_note,
        steps,
        in_inbox,
        former_task,
        former_comment,
        notification,
    })
}

/// A task moved to beta's scope takes with it, unchanged, itself, its messages (the note that is
/// one of its steps among them), the relations from it and from its messages (that note's
/// `step_of` among them) and its former ids; what stays (a dependency's target and a dependent,
/// the citation's decision, the task that is one of its steps with that task's `step_of`, the scope
/// it left, its notification, the principals) stays in alpha, and its checklist still shows both
/// steps. Its scope of alpha is retracted with the move as the reason, it is worked in `Commons`,
/// and one comment by the mover says where it came from.
#[tokio::test]
async fn a_moved_task_takes_what_belongs_to_it_and_leaves_what_does_not() -> Result<()> {
    let t = two().await?;
    let f = filed(&t).await?;
    let before = ops::json_of_task(&t.alpha.get::<(TaskView, TaskParts)>(f.task).await?, None, None)?;

    let moved =
        moving(&t, &t.alpha, t.daniel, &[f.task], to_beta(&t).await?, Some("it is beta's work")).await?.remove(0);

    assert!(moved.moved && moved.from.name == "alpha" && !moved.kept_scopes, "{moved:?}");
    let brought = Brought { messages: 4, relations: 5, former_ids: 2 };
    assert_eq!(
        moved.brought, brought,
        "the comment, its two replies and the note; worked_in, depends_on, cites, the mention and the note's step_of"
    );
    assert_eq!((moved.taken_off.as_slice(), moved.worked_in.as_slice()), (&[t.inbox][..], &[t.commons][..]));
    let after = ops::json_of_task(&t.beta.get::<(TaskView, TaskParts)>(f.task).await?, None, None)?;
    assert_eq!(after, before, "every field unchanged");
    for message in [f.comment, f.reply, f.reply_of_the_thread_alone, f.step_note] {
        assert_eq!(project_of::<PlacementView>(&t, message).await?, "beta");
    }
    for relation in [f.mention, f.depends_on, f.cites, f.in_inbox, f.steps[1]] {
        assert_eq!(project_of::<RelationView>(&t, relation).await?, "beta", "relation {relation}");
    }
    for former in t.beta.former_ids_of(&[f.task, f.comment]).await? {
        assert!(t.beta.owns(&former), "the former id {} went with its record", former.former()?);
    }
    for task in [f.prerequisite, f.dependent, f.step_task] {
        assert_eq!(project_of::<TaskView>(&t, task).await?, "alpha", "task {task} stays");
    }
    assert_eq!(project_of::<RelationView>(&t, f.steps[0]).await?, "alpha", "a task's step_of is that task's");
    assert_eq!(project_of::<RelationView>(&t, f.depended_on_by).await?, "alpha", "a relation into it stays");
    let checklist: Vec<EntityId> = ops::steps(&t.beta, f.task).await?.iter().map(View::id).collect();
    assert_eq!(checklist, f.steps, "the checklist reads its steps by the task's id, wherever each is");
    assert_eq!(project_of::<DecisionView>(&t, f.decision).await?, "alpha");
    assert_eq!(project_of::<ScopeView>(&t, t.inbox).await?, "alpha");
    assert_eq!(project_of::<NotificationView>(&t, f.notification).await?, "alpha");
    assert_eq!(project_of::<PrincipalView>(&t, t.alice).await?, "alpha");

    let left = t.beta.relation(f.in_inbox).await?;
    assert_eq!(left.status()?, RelationStatus::Retracted);
    assert_eq!(left.closed_reason()?.as_deref(), Some("the task moved from alpha to beta"));
    let (_, (said, written, comment)): (PlacementView, MessageParts) =
        t.beta.get(moved.comment.expect("the move's comment")).await?;
    assert_eq!(ops::text(said.content())?, "Moved from alpha to beta: it is beta's work");
    assert_eq!(comment.task()?.map(|r| r.id()).transpose()?, Some(f.task));
    assert_eq!(written.by()?.id()?, t.daniel, "by the mover, alpha's principal");
    let comments = ops::messages_about(&t.beta, "task", f.task).await?;
    assert_eq!(comments.len(), 4, "the move wrote one comment beside the three");
    Ok(())
}

/// A task with several threads takes the replies of each with it, those that name their thread alone among
/// them, and none of a thread about another task.
#[tokio::test]
async fn a_moved_task_takes_the_replies_of_each_of_its_threads() -> Result<()> {
    let t = two().await?;
    let (moving_on, staying) =
        (task(&t.alpha, t.daniel, "Write the catalog").await?, task(&t.alpha, t.daniel, "Pick the store").await?);
    let mut replies = Vec::new();
    for (about, text) in [(moving_on, "Which kinds?"), (moving_on, "In which order?"), (staying, "Which engine?")] {
        let on_it = MessageContext { task_id: Some(about), ..Default::default() };
        let opening = ops::post_message(&t.alpha, t.daniel, text, MessagePriority::Next, on_it).await?;
        replies.push(replied_in_the_thread_alone(&t.alpha, t.alice, opening, "as it was").await?);
    }
    let moved = moving(&t, &t.alpha, t.daniel, &[moving_on], to_beta(&t).await?, None).await?.remove(0);
    assert_eq!(moved.brought.messages, 4, "two comments and a reply to each");
    let mut now_in = Vec::new();
    for reply in replies {
        now_in.push(project_of::<PlacementView>(&t, reply).await?);
    }
    assert_eq!(now_in, ["beta", "beta", "alpha"]);
    Ok(())
}

/// A task of alpha's with nothing that belongs to it, and beta, on a daemon's node.
struct Hosted {
    daemon: peers::SqliteNode,
    project: uuid::Uuid,
    alpha: ProjectGraph,
    beta: ProjectGraph,
    ines: EntityId,
    task: EntityId,
}

/// What someone else writes while a task is moved.
type Meanwhile = Pin<Box<dyn Future<Output = Result<()>> + Send>>;

impl Hosted {
    async fn new() -> Result<Hosted> {
        let daemon = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
        let ctx = daemon.context_async(DEFAULT_CONTEXT).await?;
        let project = uuid::Uuid::new_v4();
        let alpha = ProjectGraph::ensure(ctx.clone(), project, "alpha").await?;
        let beta = ProjectGraph::ensure(ctx, uuid::Uuid::new_v4(), "beta").await?;
        let ines = ops::ensure_principal(&alpha, "ines", "Ines", PrincipalKind::Human, None).await?;
        let task = task(&alpha, ines, "Write the catalog").await?;
        Ok(Hosted { daemon, project, alpha, beta, ines, task })
    }

    /// Moves the task alone, as [`Hosted::moved_in_turn_with`] does.
    async fn moved_with<const N: usize>(&self, meanwhile: [Meanwhile; N]) -> Result<Moved> {
        Ok(self.moved_in_turn_with(&[self.task], meanwhile).await?.remove(0))
    }

    /// Moves `tasks` to beta from a client's node, and does each of `meanwhile` on the daemon's as the
    /// daemon is about to take one of the client's commits: the first at the one that moves [`Hosted::task`]
    /// itself, so after what belongs to it was gathered, and each other at the next one.
    async fn moved_in_turn_with<const N: usize>(
        &self,
        tasks: &[EntityId],
        meanwhile: [Meanwhile; N],
    ) -> Result<Vec<Moved>> {
        let (told, mut done) = mpsc::unbounded_channel();
        let (task, mut meanwhile, mut moving) = (self.task.to_base64(), VecDeque::from(meanwhile), false);
        let client = peers::client_of(&self.daemon, move |message| {
            let commit = match message {
                NodeMessage::Request { request, .. } => match &request.body {
                    NodeRequestBody::CommitTransaction { .. } => Some(format!("{:?}", request.body)),
                    _ => None,
                },
                _ => None,
            };
            moving |= commit.as_ref().is_some_and(|commit| commit.contains(&task));
            let now = if moving && commit.is_some() { meanwhile.pop_front() } else { None };
            let told = told.clone();
            async move {
                if let Some(now) = now {
                    let _ = told.send(now.await);
                }
            }
        })
        .await?;
        let alpha = ProjectGraph::open(client.context_async(DEFAULT_CONTEXT).await?, self.project).await?;
        let folders = tempfile::tempdir()?;
        let paths = Paths { runtime_dir: folders.path().join("run"), data_dir: folders.path().join("data") };
        paths.ensure()?;
        let lock = MoveLock::take(&paths, || panic!("no other move holds the lock")).await?;
        let to = Destination::named(&alpha, "beta", None).await?;
        let moved = task_move::place(&alpha, tasks, to, lock).await?.make(&alpha, self.ines, None).await?;
        for _ in 0..N {
            done.try_recv().context("the move made too few commits for what is written meanwhile")??;
        }
        Ok(moved)
    }

    /// The comments on the task by their texts, in order of those, each with whether it is beta's.
    async fn comments(&self) -> Result<Vec<(String, bool)>> {
        let mut comments = Vec::new();
        for (placement, (said, ..)) in ops::messages_about(&self.beta, "task", self.task).await? {
            comments.push((ops::text(said.content())?, self.beta.owns(&placement)));
        }
        comments.sort();
        Ok(comments)
    }
}

/// What was written in alpha after a move gathered what belongs to the task goes to beta with the task all
/// the same and is counted: here the reason of a hold made just before the task itself is moved, with the
/// former id its comment is given, and a dependency.
#[tokio::test]
async fn a_hold_made_while_its_task_is_moved_has_its_reason_in_the_destination() -> Result<()> {
    let h = Hosted::new().await?;
    let prerequisite = task(&h.alpha, h.ines, "Pick the store").await?;
    let (alpha, ines, on_hold) = (h.alpha.clone(), h.ines, h.task);
    let hold = async move {
        ops::hold(&alpha, ines, on_hold, "waits for the ontology").await?;
        let (comment, _) = ops::messages_about(&alpha, "task", on_hold).await?.remove(0);
        renumbered(&alpha, comment.id()).await?;
        ops::link(&alpha, ines, RelationKind::DependsOn, on_hold, prerequisite, None, false, json!({})).await?;
        Ok(())
    };
    let moved = h.moved_with([Box::pin(hold)]).await?;

    assert_eq!(h.beta.get::<TaskView>(h.task).await?.status()?, TaskStatus::OnHold);
    let both = [("Moved from alpha to beta.".into(), true), ("waits for the ontology".into(), true)];
    assert_eq!(h.comments().await?, both, "each comment, and whether it is beta's");
    assert_eq!(moved.brought, Brought { messages: 1, relations: 1, former_ids: 1 });
    Ok(())
}

/// What is written while a move takes in what came late is taken in too: the move goes on until it finds
/// nothing that came.
#[tokio::test]
async fn a_comment_written_while_a_move_takes_in_a_late_one_goes_with_the_task_too() -> Result<()> {
    let h = Hosted::new().await?;
    let comment = |text: &'static str| -> Meanwhile {
        let (alpha, ines, task) = (h.alpha.clone(), h.ines, h.task);
        Box::pin(async move {
            let on_it = MessageContext { task_id: Some(task), ..Default::default() };
            ops::post_message(&alpha, ines, text, MessagePriority::Next, on_it).await.map(drop)
        })
    };
    let moved = h.moved_with([comment("a late one"), comment("a later one")]).await?;

    let all = ["Moved from alpha to beta.", "a late one", "a later one"].map(|text| (text.to_string(), true));
    assert_eq!(h.comments().await?, all, "each comment, and whether it is beta's");
    assert_eq!(moved.brought, Brought { messages: 2, ..Default::default() });
    Ok(())
}

/// A task put in a scope of the project it leaves while it is moved is taken off that scope as off those it
/// was in before, with the move as the reason, and the move says so.
#[tokio::test]
async fn a_task_put_in_a_scope_of_the_project_it_leaves_while_it_moves_is_taken_off_it() -> Result<()> {
    let h = Hosted::new().await?;
    let inbox =
        ops::create_scope(&h.alpha, h.ines, CreateScope { title: "Inbox".into(), ..Default::default() }).await?;
    let (alpha, ines, task) = (h.alpha.clone(), h.ines, h.task);
    let into_the_inbox = async move {
        ops::link(&alpha, ines, RelationKind::WorkedIn, task, inbox, None, false, json!({})).await.map(drop)
    };
    let moved = h.moved_with([Box::pin(into_the_inbox)]).await?;

    assert_eq!((moved.taken_off.as_slice(), moved.worked_in.as_slice()), (&[inbox][..], &[][..]));
    let relations = ops::relations_from(&h.beta, h.task, Some(RelationKind::WorkedIn)).await?;
    let [relation] = &relations[..] else { panic!("one relation to the scope, not {}", relations.len()) };
    assert_eq!(relation.status()?, RelationStatus::Retracted);
    assert_eq!(relation.closed_reason()?.as_deref(), Some("the task moved from alpha to beta"));
    assert_eq!(moved.brought, Brought { relations: 1, ..Default::default() });
    Ok(())
}

/// A relation of a kind this build does not know that is written while its task moves is changed no more
/// than one that was there before: it stays in the project the task left, with its former id, and the move
/// fails, naming it. By then the task has moved with everything else that was written about it meanwhile, is
/// off the scope it was put in, and is the last to move of those given.
#[tokio::test]
async fn a_relation_of_an_unknown_kind_written_while_its_task_moves_stays_and_fails_the_move() -> Result<()> {
    let h = Hosted::new().await?;
    let next = task(&h.alpha, h.ines, "Pick the store").await?;
    let inbox =
        ops::create_scope(&h.alpha, h.ines, CreateScope { title: "Inbox".into(), ..Default::default() }).await?;
    let (alpha, ines, moving) = (h.alpha.clone(), h.ines, h.task);
    let seconded_and_held = async move {
        let seconded =
            make_relation(&alpha, ines, Some("seconded_by"), (moving, next), RelationStatus::Accepted).await?;
        renumbered(&alpha, seconded).await?;
        ops::hold(&alpha, ines, moving, "waits for the ontology").await?;
        ops::link(&alpha, ines, RelationKind::WorkedIn, moving, inbox, None, false, json!({})).await.map(drop)
    };
    let alpha = h.alpha.clone();
    let commented = async move {
        let on_it = MessageContext { task_id: Some(moving), ..Default::default() };
        ops::post_message(&alpha, ines, "a later one", MessagePriority::Next, on_it).await.map(drop)
    };
    let meanwhile: [Meanwhile; 2] = [Box::pin(seconded_and_held), Box::pin(commented)];
    let refused = h.moved_in_turn_with(&[h.task, next], meanwhile).await.unwrap_err();

    let Some(ChangeRefused::UnknownKind { relation, word }) = refused.downcast_ref() else { panic!("{refused:?}") };
    assert_eq!(word, "seconded_by");
    let all = ["Moved from alpha to beta.", "a later one", "waits for the ontology"].map(|c| (c.to_string(), true));
    assert_eq!(h.comments().await?, all, "each comment, and whether it is beta's");
    let mut relations = Vec::new();
    for r in ops::relations_from(&h.beta, h.task, None).await? {
        relations.push((r.to_id()?, r.status()?, h.beta.owns(&r)));
    }
    relations.sort_by_key(|(_, _, betas)| *betas);
    let expected = [(next, RelationStatus::Accepted, false), (inbox, RelationStatus::Retracted, true)];
    assert_eq!(relations, expected, "what each relation is to, its status, and whether it is beta's");
    let former = h.alpha.former_ids_of(&[*relation]).await?;
    assert_eq!(former.iter().map(|f| h.alpha.owns(f)).collect::<Vec<_>>(), [true], "its former id is alpha's");
    assert!(h.beta.get::<TaskView>(h.task).await.is_ok(), "the task is beta's");
    assert!(h.alpha.get::<TaskView>(next).await.is_ok(), "the task given after it is alpha's");
    let said = format!(
        "the task `{}` moved to beta, but not with all that was written about it meanwhile, and no task given after it was moved",
        &h.task.to_base64()[..8]
    );
    assert_eq!(refused.to_string(), said);
    Ok(())
}

/// Every connection of a moved task is found from both of its ends: a dependency on a task that
/// stays, which gates its readiness and is named with alpha; a dependent that stays, which waits on
/// it in beta; and a decision of alpha's it cites, named with alpha.
#[tokio::test]
async fn each_connection_of_a_moved_task_is_found_from_both_ends() -> Result<()> {
    let t = two().await?;
    let prerequisite = task(&t.alpha, t.daniel, "Pick the store").await?;
    let spec = CreateTask { title: "Write the catalog".into(), after: vec![prerequisite], ..Default::default() };
    let moving = ops::create_task(&t.alpha, t.daniel, spec).await?;
    let spec = CreateTask { title: "Publish the catalog".into(), after: vec![moving], ..Default::default() };
    let dependent = ops::create_task(&t.alpha, t.daniel, spec).await?;
    let ruling = CreateDecision { title: "One catalog".into(), decided_by: Some(t.daniel), ..Default::default() };
    let decision = ops::create_decision(&t.alpha, t.daniel, ruling).await?;
    let cites = ops::cite(&t.alpha, t.daniel, moving, decision, None).await?;

    self::moving(&t, &t.alpha, t.daniel, &[moving], to_beta(&t).await?, None).await?;

    let ends = |relations: Vec<RelationView>| {
        relations.iter().map(|r| (r.from_id().unwrap(), r.to_id().unwrap())).collect::<Vec<_>>()
    };
    assert_eq!(
        ends(ops::relations_from(&t.beta, moving, Some(RelationKind::DependsOn)).await?),
        [(moving, prerequisite)]
    );
    assert_eq!(
        ends(ops::relations_to(&t.alpha, prerequisite, Some(RelationKind::DependsOn)).await?),
        [(moving, prerequisite)]
    );
    assert_eq!(ends(ops::relations_to(&t.beta, moving, Some(RelationKind::DependsOn)).await?), [(dependent, moving)]);
    assert_eq!(
        ends(ops::relations_from(&t.alpha, dependent, Some(RelationKind::DependsOn)).await?),
        [(dependent, moving)]
    );
    let blocked = |task, project: &str| {
        Readiness::NotReady(vec![NotReadyReason::BlockedByTaskIn { task, project: project.into() }])
    };
    let readiness =
        |graph: ProjectGraph, task| async move { ops::readiness(&graph, &graph.get::<TaskView>(task).await?).await };
    assert_eq!(readiness(t.beta.clone(), moving).await?, blocked(prerequisite, "alpha"));
    assert_eq!(readiness(t.alpha.clone(), dependent).await?, blocked(moving, "beta"));
    ops::transition(&t.alpha, t.daniel, prerequisite, Verb::Done, None).await?;
    assert_eq!(readiness(t.beta.clone(), moving).await?, Readiness::Ready, "readiness follows the dependency");
    assert!(ops::ready_tasks(&t.beta, None).await?.iter().any(|(task, _)| task.id() == moving));

    assert_eq!(ops::relations_to(&t.alpha, decision, Some(RelationKind::Cites)).await?[0].id(), cites);
    assert_eq!(ops::relations_from(&t.beta, moving, Some(RelationKind::Cites)).await?[0].id(), cites);
    let named = ops::describe(&t.beta, decision).await?.map(|(_, name)| name);
    assert_eq!(named.as_deref(), Some("D1 (One catalog) in alpha"));
    let named = ops::describe(&t.alpha, moving).await?.map(|(_, name)| name);
    assert_eq!(named.as_deref(), Some("Write the catalog in beta"));
    Ok(())
}

/// The principals a moved task names stay the ones they were, alpha's, each named with alpha in
/// beta: its assignee, the author of its comment, the maker of its relations and the mover, who
/// wrote the comment that records the move.
#[tokio::test]
async fn the_principals_a_moved_task_names_stay_alphas_and_are_named_with_alpha() -> Result<()> {
    let t = two().await?;
    let f = filed(&t).await?;
    let moved = moving(&t, &t.alpha, t.daniel, &[f.task], to_beta(&t).await?, None).await?.remove(0);

    let moving: TaskView = t.beta.get(f.task).await?;
    assert_eq!(ops::assignee_of(&moving)?, Some(t.alice));
    assert_eq!(ops::handle_of(&t.beta, t.alice).await?, "impl-alice in alpha");
    let (_, comment): (PlacementView, CreatedView) = t.beta.get(f.comment).await?;
    assert_eq!(comment.by()?.id()?, t.daniel);
    assert_eq!(t.beta.relation(f.depends_on).await?.created_by()?.id()?, t.daniel);
    let (_, record): (PlacementView, CreatedView) = t.beta.get(moved.comment.expect("the move's comment")).await?;
    assert_eq!(record.by()?.id()?, t.daniel);
    assert_eq!(ops::handle_of(&t.beta, t.daniel).await?, "dnorman in alpha", "not beta's dnorman");
    assert_ne!(t.daniel, t.their_daniel);
    Ok(())
}

/// The ids a moved task and its comment had before they were renumbered find them in beta, typed
/// in beta as in alpha, whole or by their start.
#[tokio::test]
async fn the_former_ids_of_a_moved_task_and_its_messages_find_them_in_the_destination() -> Result<()> {
    let t = two().await?;
    let f = filed(&t).await?;
    moving(&t, &t.alpha, t.daniel, &[f.task], to_beta(&t).await?, None).await?;

    for (former, record) in [(&f.former_task, f.task), (&f.former_comment, f.comment)] {
        let here = ops::locate(&t.beta, &former[..8], ops::ANY).await?;
        assert_eq!((here.id, here.project), (record, Whose::This), "{former}");
        let from_alpha = ops::locate(&t.alpha, former, ops::ANY).await?;
        assert_eq!(from_alpha.id, record);
        assert!(matches!(from_alpha.project, Whose::Other(p) if p.name == "beta"), "{former}");
    }
    Ok(())
}

/// A move that stopped after some of what belongs to the task reached beta, the task not yet,
/// finishes when run again: the rest is taken in, the task moves, and one comment records it.
#[tokio::test]
async fn a_move_stopped_before_the_task_moved_finishes_when_run_again() -> Result<()> {
    let t = two().await?;
    let f = filed(&t).await?;
    put::<PlacementView>(&t, &t.beta, f.comment).await?;
    put::<RelationView>(&t, &t.beta, f.depends_on).await?;
    put::<RelationView>(&t, &t.beta, f.steps[1]).await?;

    let moved = moving(&t, &t.alpha, t.daniel, &[f.task], to_beta(&t).await?, None).await?.remove(0);

    assert!(moved.moved);
    assert_eq!(moved.brought, Brought { messages: 3, relations: 3, former_ids: 2 }, "what was left");
    assert_eq!(project_of::<TaskView>(&t, f.task).await?, "beta");
    for message in [f.comment, f.reply, f.reply_of_the_thread_alone, f.step_note] {
        assert_eq!(project_of::<PlacementView>(&t, message).await?, "beta");
    }
    for relation in [f.mention, f.depends_on, f.cites, f.in_inbox, f.steps[1]] {
        assert_eq!(project_of::<RelationView>(&t, relation).await?, "beta", "relation {relation}");
    }
    assert_eq!(ops::messages_about(&t.beta, "task", f.task).await?.len(), 4, "one comment records the move");
    Ok(())
}

/// A task in beta already with a record of it left in alpha, as a comment a client that had not
/// heard of the move wrote there, is reported as there already when the move runs again, from beta
/// where the task is: the record is taken in, and no second comment is written. Run once more, it
/// takes nothing; and run into another of beta's scopes, it keeps the scopes it has, saying so.
#[tokio::test]
async fn a_task_there_already_takes_in_a_record_left_behind_and_keeps_its_scopes() -> Result<()> {
    let t = two().await?;
    let f = filed(&t).await?;
    moving(&t, &t.alpha, t.daniel, &[f.task], to_beta(&t).await?, None).await?;
    put::<PlacementView>(&t, &t.alpha, f.reply).await?;
    let lock = MoveLock::take(&t.paths, || panic!("no other move holds the lock")).await?;
    let placed = task_move::place(&t.alpha, &[f.task], to_beta(&t).await?, lock).await?;
    assert_eq!(placed.runs_in(&t.alpha), Whose::Other(placed.destination().project.clone()), "it runs in beta");
    drop(placed);

    let again = moving(&t, &t.beta, t.their_daniel, &[f.task], to_beta(&t).await?, None).await?.remove(0);
    assert!(!again.moved && again.comment.is_none() && !again.kept_scopes, "{again:?}");
    assert_eq!(again.from.name, "beta");
    assert_eq!(again.brought, Brought { messages: 1, ..Default::default() });
    assert_eq!(project_of::<PlacementView>(&t, f.reply).await?, "beta");
    assert_eq!(ops::messages_about(&t.beta, "task", f.task).await?.len(), 4, "no second comment");

    let once_more = moving(&t, &t.beta, t.their_daniel, &[f.task], to_beta(&t).await?, None).await?.remove(0);
    assert_eq!((once_more.moved, once_more.brought), (false, Brought::default()));

    let annex = CreateScope { title: "Annex".into(), ..Default::default() };
    ops::create_scope(&t.beta, t.their_daniel, annex).await?;
    let elsewhere = Destination::named(&t.beta, "beta", Some("Annex")).await?;
    let kept = moving(&t, &t.beta, t.their_daniel, &[f.task], elsewhere, None).await?.remove(0);
    assert!(kept.kept_scopes && !kept.moved, "{kept:?}");
    assert_eq!(kept.worked_in, vec![t.commons], "the task keeps the scope it has, and is put in no other");
    Ok(())
}

/// Every record of every component a project holds, by id, for checking that a refusal wrote nothing.
async fn everything(graph: &ProjectGraph) -> Result<Vec<EntityId>> {
    let mut all: Vec<EntityId> = Vec::new();
    all.extend(graph.all::<TaskView>().await?.iter().map(View::id));
    all.extend(graph.all::<RelationView>().await?.iter().map(View::id));
    all.extend(graph.all::<(PlacementView, MessageRoutingView)>().await?.iter().map(|(placement, _)| placement.id()));
    all.extend(graph.all::<FormerIdView>().await?.iter().map(View::id));
    all.extend(graph.all::<ScopeView>().await?.iter().map(View::id));
    all.sort();
    Ok(all)
}

/// Each refusal is typed and says what to do, and writes nothing: an id that names no task, tasks
/// of two projects, a project the node does not hold, a scope of another project than the
/// destination, and a move made from another project than the one it was placed in. A move that
/// names no scope takes a task into none, into a destination with an active scope as into one with
/// none.
#[tokio::test]
async fn each_refusal_is_typed_and_writes_nothing_and_a_move_naming_no_scope_takes_a_task_into_none() -> Result<()> {
    let t = two().await?;
    let gamma = ProjectGraph::ensure(t.node.clone(), uuid::Uuid::new_v4(), "gamma").await?;
    let theirs =
        task(&gamma, ops::ensure_principal(&gamma, "dnorman", "Daniel", PrincipalKind::Human, None).await?, "Gamma's")
            .await?;
    let ours = task(&t.alpha, t.daniel, "Alpha's").await?;
    let before = (everything(&t.alpha).await?, everything(&t.beta).await?, everything(&gamma).await?);
    let refused = |e: anyhow::Error| e.downcast::<Refused>().expect("a typed refusal");
    let to = to_beta(&t).await?;

    let nothing = EntityId::random();
    let e = refused(moving(&t, &t.alpha, t.daniel, &[ours, nothing], to.clone(), None).await.unwrap_err());
    assert_eq!(e, Refused::NoTask(nothing));
    let e = refused(moving(&t, &t.alpha, t.daniel, &[ours, theirs], to.clone(), None).await.unwrap_err());
    let named = vec![
        (ours.to_base64()[..8].to_string(), "alpha".to_string()),
        (theirs.to_base64()[..8].to_string(), "gamma".to_string()),
    ];
    assert_eq!(e, Refused::SeveralProjects(named));
    assert!(e.to_string().contains("move each project's tasks with a command of their own"), "{e}");
    let e = refused(Destination::named(&t.alpha, "nowhere", None).await.expect_err("no such project"));
    assert!(matches!(&e, Refused::NoProject { named, held } if named == "nowhere" && held.len() == 3), "{e}");
    let elsewhere = t.inbox.to_base64();
    let e = refused(Destination::named(&t.alpha, "beta", Some(&elsewhere)).await.expect_err("alpha's scope"));
    let (scope, title) = (elsewhere[..8].to_string(), "Inbox".to_string());
    let of_alpha = Refused::ScopeElsewhere { scope, title, project: "alpha".into(), destination: "beta".into() };
    assert_eq!(e, of_alpha);
    let lock = MoveLock::take(&t.paths, || panic!("no other move holds the lock")).await?;
    let placed = task_move::place(&t.alpha, &[ours], to.clone(), lock).await?;
    let e = refused(placed.make(&t.beta, t.their_daniel, None).await.unwrap_err());
    assert_eq!(e, Refused::RunsElsewhere { project: "alpha".into() });
    drop(placed);
    assert_eq!((everything(&t.alpha).await?, everything(&t.beta).await?, everything(&gamma).await?), before);

    let to_gamma = Destination::named(&t.alpha, "GAMMA", None).await?;
    let moved = moving(&t, &t.alpha, t.daniel, &[ours], to_gamma, None).await?.remove(0);
    assert!(moved.moved && moved.worked_in.is_empty(), "{moved:?}");
    assert_eq!(project_of::<TaskView>(&t, ours).await?, "another");
    let unscoped = task(&t.alpha, t.daniel, "Into beta, in no scope").await?;
    let to_beta_whole = Destination::named(&t.alpha, "beta", None).await?;
    assert_eq!(to_beta_whole.scope, None, "beta's active scope asks for nothing");
    let moved = moving(&t, &t.alpha, t.daniel, &[unscoped], to_beta_whole, None).await?.remove(0);
    assert!(moved.moved && moved.worked_in.is_empty(), "{moved:?}");
    assert_eq!(project_of::<TaskView>(&t, unscoped).await?, "beta");
    Ok(())
}

/// What a live query names, as its change sets say: each record added to it, and each removed.
struct Heard {
    arrived: mpsc::UnboundedReceiver<(EntityId, bool)>,
    _query: Box<dyn std::any::Any + Send>,
    _guard: ankurah::signals::SubscriptionGuard,
}

impl Heard {
    fn on<V: InProjectView>(query: impl Into<LiveQuery<V>>) -> Heard {
        let query = query.into();
        let (tx, arrived) = mpsc::unbounded_channel();
        let _guard = query.subscribe(move |changes: ChangeSet<V>| {
            for change in &changes.changes {
                match change {
                    ItemChange::Add { item, .. } => {
                        let _ = tx.send((item.id(), true));
                    }
                    ItemChange::Remove { item, .. } => {
                        let _ = tx.send((item.id(), false));
                    }
                    ItemChange::Initial { .. } | ItemChange::Update { .. } => {}
                }
            }
        });
        Heard { arrived, _query: Box::new(query), _guard }
    }

    /// Returns once the query has named `id` as added (`added`) or removed; fails when a minute
    /// passes first, which only detects a change that never comes.
    async fn until(&mut self, id: EntityId, added: bool) {
        let heard = async { while self.arrived.recv().await != Some((id, added)) {} };
        tokio::time::timeout(Duration::from_secs(60), heard).await.unwrap_or_else(|_| {
            panic!("the live query never named {id} as {}", if added { "added" } else { "removed" })
        });
    }
}

/// A moved task leaves alpha's list of tasks and joins beta's, and a live query of each project's
/// tasks, opened before the move, sees it leave and arrive.
#[tokio::test]
async fn a_moved_task_leaves_the_sources_list_and_live_query_and_joins_the_destinations() -> Result<()> {
    let t = two().await?;
    let moving = task(&t.alpha, t.daniel, "Write the catalog").await?;
    let (mine, theirs) = (t.alpha.query_all::<TaskView>()?, t.beta.query_all::<TaskView>()?);
    mine.wait_initialized().await?;
    theirs.wait_initialized().await?;
    let (mut leaving, mut arriving) = (Heard::on(mine), Heard::on(theirs));

    self::moving(&t, &t.alpha, t.daniel, &[moving], to_beta(&t).await?, None).await?;

    leaving.until(moving, false).await;
    arriving.until(moving, true).await;
    assert!(t.alpha.all::<TaskView>().await?.iter().all(|v| v.id() != moving));
    assert!(t.beta.all::<TaskView>().await?.iter().any(|v| v.id() == moving));
    assert!(t.alpha.get::<TaskView>(moving).await.is_err() && t.beta.get::<TaskView>(moving).await.is_ok());
    Ok(())
}

/// A task worked in the destination's scope already, by a relation alpha made, keeps that one: the
/// move makes no second.
#[tokio::test]
async fn a_task_worked_in_the_destinations_scope_already_is_not_given_it_twice() -> Result<()> {
    let t = two().await?;
    let moving = task(&t.alpha, t.daniel, "Write the catalog").await?;
    ops::link(&t.alpha, t.daniel, RelationKind::WorkedIn, moving, t.commons, None, false, json!({})).await?;
    let moved = self::moving(&t, &t.alpha, t.daniel, &[moving], to_beta(&t).await?, None).await?.remove(0);
    assert_eq!(moved.worked_in, vec![t.commons]);
    let accepted = ops::relations_from(&t.beta, moving, Some(RelationKind::WorkedIn))
        .await?
        .into_iter()
        .filter(|r| r.status().ok() == Some(RelationStatus::Accepted))
        .count();
    assert_eq!(accepted, 1);
    Ok(())
}

/// A relation is its `from` end's, through every move: S, a task, is a step of P. P moves to beta,
/// and the step stays in alpha with S; S moves to gamma, and the step goes with it; P's move run
/// again finds P there already and takes nothing, so the step stays in gamma. P's checklist shows S
/// throughout.
#[tokio::test]
async fn a_step_that_is_a_task_stays_with_that_task_through_each_move() -> Result<()> {
    let t = two().await?;
    let gamma = ProjectGraph::ensure(t.node.clone(), uuid::Uuid::new_v4(), "gamma").await?;
    let p = task(&t.alpha, t.daniel, "Write the catalog").await?;
    let s = task(&t.alpha, t.daniel, "Name the kinds").await?;
    let step = ops::add_step(&t.alpha, t.daniel, p, s).await?;
    let checklist = |graph: ProjectGraph| async move {
        anyhow::Ok(ops::steps(&graph, p).await?.iter().map(View::id).collect::<Vec<_>>())
    };

    let moved = moving(&t, &t.alpha, t.daniel, &[p], to_beta(&t).await?, None).await?.remove(0);
    assert_eq!(moved.brought, Brought::default(), "P holds nothing but itself: {moved:?}");
    assert_eq!(project_of::<RelationView>(&t, step).await?, "alpha", "the step is S's, and S is in alpha");
    assert_eq!(checklist(t.beta.clone()).await?, [step]);

    let to_gamma = Destination::named(&t.alpha, "gamma", None).await?;
    moving(&t, &t.alpha, t.daniel, &[s], to_gamma, None).await?;
    assert_eq!(project_of::<RelationView>(&t, step).await?, "another", "the step went with S to gamma");
    assert!(gamma.owns(&t.node.get::<Relation>(step).await?));

    let again = moving(&t, &t.beta, t.their_daniel, &[p], to_beta(&t).await?, None).await?.remove(0);
    assert_eq!((again.moved, again.brought), (false, Brought::default()), "{again:?}");
    assert!(gamma.owns(&t.node.get::<Relation>(step).await?), "P's move takes no relation into P");
    assert_eq!(checklist(t.beta.clone()).await?, [step]);
    Ok(())
}

/// Every record of alpha and of beta that a move may change, each relation with its status.
async fn held_by_both(t: &Two) -> Result<Vec<(EntityId, EntityId, Option<RelationStatus>)>> {
    let mut held = Vec::new();
    for graph in [&t.alpha, &t.beta] {
        let project = graph.record();
        held.extend(graph.all::<TaskView>().await?.iter().map(|v| (project, v.id(), None)));
        held.extend(graph.all::<PlacementView>().await?.iter().map(|v| (project, v.id(), None)));
        held.extend(graph.all::<FormerIdView>().await?.iter().map(|v| (project, v.id(), None)));
        for r in graph.all::<RelationView>().await? {
            held.push((project, r.id(), Some(r.status()?)));
        }
    }
    held.sort();
    Ok(held)
}

/// A move of three tasks, of which one with a comment on it, and another, hold relations of kinds this
/// build does not know, is refused whole, saying of each of the two how many it has and of which words, and
/// the task before them stays where it was too: nothing is written.
#[tokio::test]
async fn a_move_that_would_take_along_relations_of_unknown_kinds_moves_no_task() -> Result<()> {
    let t = two().await?;
    let plain = task(&t.alpha, t.daniel, "Name the kinds").await?;
    let f = filed(&t).await?;
    let another = task(&t.alpha, t.daniel, "Sort the kinds").await?;
    let made =
        [("seconded_by", f.task), ("borrowed_from", f.comment), ("seconded_by", f.comment), ("borrowed_from", another)];
    for (word, from) in made {
        make_relation(&t.alpha, t.daniel, Some(word), (from, f.prerequisite), RelationStatus::Accepted).await?;
    }
    let before = held_by_both(&t).await?;

    let tasks = [plain, f.task, another];
    let refused = moving(&t, &t.alpha, t.daniel, &tasks, to_beta(&t).await?, None).await.unwrap_err();

    let Some(Refused::UnknownKinds(kept)) = refused.downcast_ref() else { panic!("{refused:?}") };
    let kept: Vec<_> = kept.iter().map(|(task, unknown)| (&task[..], unknown.by_word().collect::<Vec<_>>())).collect();
    let (its, anothers) = (&f.task.to_base64()[..8], &another.to_base64()[..8]);
    assert_eq!(kept, [(its, vec![("borrowed_from", 1), ("seconded_by", 2)]), (anothers, vec![("borrowed_from", 1)])]);
    let words = format!(
        "`{its}` has 3 relations of kinds this build does not know: borrowed_from 1, seconded_by 2; \
         `{anothers}` has 1 relation of a kind this build does not know: borrowed_from 1"
    );
    assert!(refused.to_string().ends_with(&words), "{refused}");
    assert_eq!(held_by_both(&t).await?, before);
    Ok(())
}

/// A relation of a kind this build does not know that a move would not change keeps no task: one into the
/// task, which stays with its `from` end, and one from the task that is in the destination already.
#[tokio::test]
async fn a_relation_of_an_unknown_kind_that_a_move_leaves_as_it_is_does_not_refuse_it() -> Result<()> {
    let t = two().await?;
    let (moving, stays) =
        (task(&t.alpha, t.daniel, "Name the kinds").await?, task(&t.alpha, t.daniel, "Pick the store").await?);
    let into =
        make_relation(&t.alpha, t.daniel, Some("seconded_by"), (stays, moving), RelationStatus::Accepted).await?;
    let there =
        make_relation(&t.beta, t.daniel, Some("borrowed_from"), (moving, stays), RelationStatus::Accepted).await?;
    let moved = self::moving(&t, &t.alpha, t.daniel, &[moving], to_beta(&t).await?, None).await?.remove(0);
    assert!(moved.moved, "{moved:?}");
    assert_eq!(
        (project_of::<RelationView>(&t, into).await?, project_of::<RelationView>(&t, there).await?),
        ("alpha", "beta")
    );
    Ok(())
}

/// A relation from the task whose kind is missing is broken, and a move that would take it along is
/// refused, naming the relation and the task it is from of the two that would move, and writes nothing.
#[tokio::test]
async fn a_move_that_would_take_along_a_relation_with_no_kind_fails_and_writes_nothing() -> Result<()> {
    let t = two().await?;
    let (moving, other) =
        (task(&t.alpha, t.daniel, "Name the kinds").await?, task(&t.alpha, t.daniel, "Pick the store").await?);
    let broken = make_relation(&t.alpha, t.daniel, None, (moving, other), RelationStatus::Accepted).await?;
    let before = held_by_both(&t).await?;
    let refused = self::moving(&t, &t.alpha, t.daniel, &[other, moving], to_beta(&t).await?, None).await.unwrap_err();
    let Some(ChangeRefused::KindNotRead { relation, .. }) = refused.downcast_ref() else { panic!("{refused:?}") };
    assert_eq!(*relation, broken);
    let said = format!("{refused:#}");
    let task = format!("the task `{}`", &moving.to_base64()[..8]);
    assert!(said.contains(&task) && said.contains(&broken.to_string()), "{said}");
    assert!(said.ends_with("property is missing"), "{said}");
    assert_eq!(held_by_both(&t).await?, before);
    Ok(())
}

/// A message that belongs to two tasks, a reply about the one in a thread about the other, is taken along
/// once when both move together.
#[tokio::test]
async fn a_message_that_belongs_to_two_tasks_moved_together_is_taken_along_once() -> Result<()> {
    let t = two().await?;
    let (first, second) =
        (task(&t.alpha, t.daniel, "Name the kinds").await?, task(&t.alpha, t.daniel, "Pick the store").await?);
    let on_first = MessageContext { task_id: Some(first), ..Default::default() };
    let opening = ops::post_message(&t.alpha, t.daniel, "the catalog first", MessagePriority::Next, on_first).await?;
    let (placement, said, created, routing) = by_hand(t.alpha.project(), t.alice, fwd_core::now_ms(), "then the store");
    let said = Message { reply_to: Some(Ref::new(opening)), thread: Some(Ref::new(opening)), ..said };
    let routing = MessageRouting { task: Some(Ref::new(second)), ..routing };
    let trx = t.alpha.begin();
    let reply = trx.create(&(placement, said, created, routing)).await?.0.id();
    trx.commit().await?;

    let moved = moving(&t, &t.alpha, t.daniel, &[first, second], to_beta(&t).await?, None).await?;

    assert_eq!(moved.iter().map(|m| m.brought.messages).collect::<Vec<_>>(), [2, 0], "{moved:?}");
    assert_eq!(project_of::<PlacementView>(&t, reply).await?, "beta");
    Ok(())
}
