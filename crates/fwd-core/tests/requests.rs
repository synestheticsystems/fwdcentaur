//! What a client's read of a record costs in requests to the daemon, as a command's node and a
//! page's are clients: one, for a record of its project read by its id (`ProjectGraph::get`),
//! whether the read names one component of it or several, one for a record that another cites,
//! whichever kind it proves to be (`ProjectGraph::follow_any`), one for an id a page looks for among
//! the former ids (`ProjectGraph::renumbered_own_first`), or for the start of one that a session's view
//! is read for (`session_view::read`), and one more until it has learned that the node keeps any, one
//! for each part of the records whose messages it reads together
//! (`ProjectGraph::messages_about_any`), as a task's move reads the replies in its threads and
//! `fwd graph` the messages of the tasks it lists, and none more for each message among a principal's
//! work (`naming::Loaded`), which tells by itself whether a migration made it, also where its task moves
//! to another project before the next request. Every trip more is paid by each record a command or a page
//! reads so.

#[path = "common/highlight.rs"]
mod highlight;
#[path = "common/nobodys.rs"]
mod nobodys;
#[path = "common/peers.rs"]
mod peers;

use ankurah::proto::NodeMessage;
use ankurah::{policy::DEFAULT_CONTEXT, EntityId};
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;
use fwd_core::durable;
use fwd_core::hold;
use fwd_core::intentions::{self, IntentionParts};
use fwd_core::memories::{self, Actor, NewMemory};
use fwd_core::model::{
    AgentRole, FormerId, FormerIdView, MessagePriority, MessageRoutingView, Migrated, PlacementView, PrincipalKind,
    RelationKind, StoredRelationKind, TaskView,
};
use fwd_core::naming;
use fwd_core::ops::{self, CreateDecision, CreateScope, CreateTask, MessageContext};
use fwd_core::project::Paths;
use fwd_core::project_graph::{Followed, ProjectGraph, Referent, IDS_PER_READ};
use fwd_core::session_view::{self, Reader};
use fwd_core::task_move::{self, Destination, MoveLock};
use fwd_core::working_set::Holder;
use nobodys::nobodys;
use peers::SqliteNode;
use serde_json::json;
use std::collections::BTreeSet;
use std::future::Future;
use std::sync::{Arc, Mutex};
use tokio::sync::oneshot;

/// What a client has asked the daemon for, one text for each request: whatever a request asks, a record
/// by its id or the records a query selects, its text holds each id it names.
#[derive(Clone, Default)]
struct Asked {
    requests: Arc<Mutex<Vec<String>>>,
    pause: Arc<Mutex<Option<Pause>>>,
}

/// A stop in a client's way to the daemon, at its first request after one that selects records by the
/// property `after`: whoever set it is told when it is `reached`, and the request goes on when it is
/// `over`.
struct Pause {
    after: &'static str,
    reached: oneshot::Sender<()>,
    over: oneshot::Receiver<()>,
}

impl Asked {
    /// Hears a message on its way to the daemon, which goes on once what this gives is over.
    fn hear(&self, message: &NodeMessage) -> impl Future<Output = ()> {
        let mut due = None;
        if let NodeMessage::Request { request, .. } = message {
            due =
                self.pause.lock().expect("no test panicked holding it").take_if(|pause| self.times_by(pause.after) > 0);
            self.requests.lock().expect("no test panicked holding it").push(format!("{:?}", request.body));
        }
        async move {
            if let Some(Pause { reached, over, .. }) = due {
                // Either end is gone only with the test that set the pause.
                let _ = reached.send(());
                let _ = over.await;
            }
        }
    }

    /// Sets a [`Pause`] at the client's first request after one that selects records by `label`, and
    /// gives what tells that it is reached and what ends it.
    fn pause_after(&self, label: &'static str) -> (oneshot::Receiver<()>, oneshot::Sender<()>) {
        let ((reached, is_reached), (end, over)) = (oneshot::channel(), oneshot::channel());
        *self.pause.lock().expect("no test panicked holding it") = Some(Pause { after: label, reached, over });
        (is_reached, end)
    }

    /// Takes back a [`Pause`] the client has not reached, once it asks for nothing more, so that whoever
    /// waits for the pause hears that it never comes instead of waiting for ever.
    fn take_back_pause(&self) {
        self.pause.lock().expect("no test panicked holding it").take();
    }

    /// How many requests the daemon has been sent.
    fn in_all(&self) -> usize {
        self.requests.lock().expect("no test panicked holding it").len()
    }

    /// How many requests to the daemon have selected records by the property `label`.
    fn times_by(&self, label: &str) -> usize {
        let named = format!("label: {label:?}");
        self.requests.lock().expect("no test panicked holding it").iter().filter(|asked| asked.contains(&named)).count()
    }

    /// How many requests to the daemon have named `id`.
    fn times(&self, id: EntityId) -> usize {
        let id = id.to_base64();
        self.requests.lock().expect("no test panicked holding it").iter().filter(|asked| asked.contains(&id)).count()
    }
}

/// A client's node joined to `daemon`, and what it asks the daemon for from then on.
async fn client_of(daemon: &SqliteNode) -> Result<(SqliteNode, Asked)> {
    let asked = Asked::default();
    let heard = asked.clone();
    let client = peers::client_of(daemon, move |message| heard.hear(message)).await?;
    Ok((client, asked))
}

#[tokio::test]
async fn a_client_asks_the_daemon_once_for_a_record_it_reads_by_its_id() -> Result<()> {
    let daemon = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
    let uuid = uuid::Uuid::new_v4();
    let hosted = ProjectGraph::ensure(daemon.context_async(DEFAULT_CONTEXT).await?, uuid, "alpha").await?;
    let ines = ops::ensure_principal(&hosted, "ines", "Ines", PrincipalKind::Human, None).await?;
    let spec = CreateTask { title: "Cap the retry delay".into(), ..Default::default() };
    let task = ops::create_task(&hosted, ines, spec).await?;
    let intention =
        intentions::create(&hosted, ines, "Readers keep their place", "The list stays.".into(), None).await?;
    let intention = intention.0.id();

    let (client, asked) = client_of(&daemon).await?;
    let alpha = ProjectGraph::open(client.context_async(DEFAULT_CONTEXT).await?, uuid).await?;
    assert_eq!((asked.times(task), asked.times(intention)), (0, 0), "before either is read");
    assert_eq!(alpha.get::<TaskView>(task).await?.created_by()?.id()?, ines);
    assert_eq!(asked.times(task), 1, "a task, read by fwd's own component alone");
    let (_, (_, title, ..)): (PlacementView, IntentionParts) = alpha.get(intention).await?;
    assert_eq!(title.title()?, "Readers keep their place");
    assert_eq!(asked.times(intention), 1, "an intention, read whole");
    Ok(())
}

/// A record that another cites is asked for once, whichever kind it is, since what cites it does not say
/// the kind; and an id the node holds no record under is asked for once, and once more among the former
/// ids where the node keeps one.
#[tokio::test]
async fn a_client_asks_the_daemon_once_for_a_cited_record_of_whichever_kind() -> Result<()> {
    let daemon = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
    let uuid = uuid::Uuid::new_v4();
    let hosted = ProjectGraph::ensure(daemon.context_async(DEFAULT_CONTEXT).await?, uuid, "alpha").await?;
    let ines = ops::ensure_principal(&hosted, "ines", "Ines", PrincipalKind::Human, None).await?;
    let task = CreateTask { title: "Cap the retry delay".into(), ..Default::default() };
    let task = ops::create_task(&hosted, ines, task).await?;
    let scope = CreateScope { title: "Replication".into(), ..Default::default() };
    let scope = ops::create_scope(&hosted, ines, scope).await?;
    let decision = CreateDecision { title: "Two seconds at most".into(), ..Default::default() };
    let decision = ops::create_decision(&hosted, ines, decision).await?;
    let on_nothing = MessageContext::default();
    let message = ops::post_message(&hosted, ines, "Is it capped?", MessagePriority::Next, on_nothing).await?;
    let worked = ops::link(&hosted, ines, RelationKind::WorkedIn, task, scope, None, false, json!({})).await?;
    let anchor = highlight::whole_file(&hosted, ines).await?;
    let intention =
        intentions::create(&hosted, ines, "Readers keep their place", "The list stays.".into(), None).await?;
    let tide = ops::ensure_principal(&hosted, "impl-tide", "impl-tide", PrincipalKind::Agent, None).await?;
    let writer = Actor::read(&hosted, tide, Holder::Principal(tide)).await?;
    let new = NewMemory { title: "The delay doubles", why: "a retry came too soon", description: "" };
    let memory = memories::create(&hosted, &writer, new).await?.memory;

    let (client, asked) = client_of(&daemon).await?;
    let alpha = ProjectGraph::open(client.context_async(DEFAULT_CONTEXT).await?, uuid).await?;
    type Is = fn(&Referent) -> bool;
    let cited: [(EntityId, Is); 9] = [
        (task, |found| matches!(found, Referent::Task { title, .. } if title == "Cap the retry delay")),
        (scope, |found| matches!(found, Referent::Scope { title, .. } if title == "Replication")),
        (decision, |found| matches!(found, Referent::Decision { title, .. } if title == "Two seconds at most")),
        (message, |found| matches!(found, Referent::Message { words, .. } if words == "Is it capped?")),
        (worked, |found| {
            matches!(found, Referent::Relation { kind: StoredRelationKind::Known(RelationKind::WorkedIn) })
        }),
        (anchor, |found| matches!(found, Referent::Anchor { path, lines: None } if path == "src/net/ws.rs")),
        (ines, |found| matches!(found, Referent::Principal { handle } if handle == "ines")),
        (
            intention.0.id(),
            |found| matches!(found, Referent::Intention(title) if title.title().is_ok_and(|t| t == "Readers keep their place")),
        ),
        (
            memory.0.id(),
            |found| matches!(found, Referent::Memory(title) if title.title().is_ok_and(|t| t == "The delay doubles")),
        ),
    ];
    for (id, is) in cited {
        let before = asked.times(id);
        let Followed::Held { found, .. } = alpha.follow_any(id).await? else { panic!("{id} is not held") };
        assert!(is(&found), "{found:?}");
        assert_eq!(asked.times(id) - before, 1, "{found:?}");
    }
    let [nobodys, nobodys_either] = [(); 2].map(|()| EntityId::random());
    assert!(matches!(alpha.follow_any(nobodys).await?, Followed::NotHeld));
    assert_eq!(asked.times(nobodys), 1, "an id nothing holds, where no former id is kept");
    let trx = hosted.begin();
    trx.create(&FormerId { project: hosted.project(), former: EntityId::random().to_base64(), record: task }).await?;
    trx.commit().await?;
    assert!(matches!(alpha.follow_any(nobodys_either).await?, Followed::NotHeld));
    assert_eq!(asked.times(nobodys_either), 2, "an id nothing holds, and then the former ids");
    Ok(())
}

/// An id a page lists no record by is asked for among the former ids only where the node keeps one.
/// While it keeps none, a lookup asks whether it does, in one request that names no id; once it keeps
/// one, the first lookup asks that a last time, and each later one, of any project's graph made from
/// this one, asks for its id alone.
#[tokio::test]
async fn a_page_asks_the_daemon_for_an_id_among_the_former_ids_only_where_the_node_keeps_one() -> Result<()> {
    let daemon = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
    let uuid = uuid::Uuid::new_v4();
    let hosted = ProjectGraph::ensure(daemon.context_async(DEFAULT_CONTEXT).await?, uuid, "alpha").await?;
    let (client, asked) = client_of(&daemon).await?;
    let alpha = ProjectGraph::open(client.context_async(DEFAULT_CONTEXT).await?, uuid).await?;
    // The component's own registration is asked for with the first read of it, so that comes before.
    alpha.all::<FormerIdView>().await?;
    let looked_up = async |graph: &ProjectGraph, id: EntityId| {
        let before = asked.in_all();
        let names = graph.renumbered_own_first(id).await?;
        anyhow::Ok((names, asked.in_all() - before, asked.times(id)))
    };

    let [former, record] = [(); 2].map(|()| EntityId::random());
    assert_eq!(looked_up(&alpha, former).await?, (None, 1, 0), "the node keeps none");
    let trx = hosted.begin();
    trx.create(&FormerId { project: hosted.project(), former: former.to_base64(), record }).await?;
    trx.commit().await?;
    assert_eq!(looked_up(&alpha, former).await?, (Some(record), 2, 1), "it keeps one, as the page now learns");
    let project = alpha.projects().await?.remove(0);
    let made_from_it = alpha.graph_of_project(&project);
    assert_eq!(looked_up(&made_from_it, EntityId::random()).await?, (None, 1, 1), "which it knows from then on");
    Ok(())
}

/// A session's view asks for the former ids where its reader is named by the start of an id alone: in one
/// request, and one before it, whether the node keeps any, until that has been answered yes. For a name,
/// a principal's whole present id and this machine's identity it asks nothing of them. What the view says
/// would not tell, since it is the same where they are asked for and left unused; and the page, which names
/// its reader by a whole id, reads the view again at each change.
#[tokio::test]
async fn a_sessions_view_asks_the_daemon_for_former_ids_for_the_start_of_an_id_alone() -> Result<()> {
    let daemon = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
    let uuid = uuid::Uuid::new_v4();
    let hosted = ProjectGraph::ensure(daemon.context_async(DEFAULT_CONTEXT).await?, uuid, "alpha").await?;
    let ines = ops::ensure_principal(&hosted, "ines-w", "Ines", PrincipalKind::Human, None).await?;
    let trx = hosted.begin();
    trx.create(&FormerId { project: hosted.project(), former: EntityId::random().to_base64(), record: ines }).await?;
    trx.commit().await?;

    let (client, asked) = client_of(&daemon).await?;
    let alpha = ProjectGraph::open(client.context_async(DEFAULT_CONTEXT).await?, uuid).await?;
    let whole = ines.to_base64();
    // The components' own registrations are asked for with the first read of each, so that comes before.
    alpha.all::<FormerIdView>().await?;
    session_view::read(&alpha, "s1", Reader::Identity("ines-w")).await?;
    let requests = async |reader: Reader<'_>| {
        let before = (asked.in_all(), asked.times_by("former"));
        session_view::read(&alpha, "s1", reader).await?;
        anyhow::Ok((asked.in_all() - before.0, asked.times_by("former") - before.1))
    };
    let (view, by_former_id) = requests(Reader::Identity("ines-w")).await?;
    assert_eq!(by_former_id, 0, "for the identity");
    assert_eq!(requests(Reader::Named("ines-w")).await?, (view, 0), "for a name");
    assert_eq!(requests(Reader::Named(&whole)).await?, (view, 0), "for a whole present id");
    let start = Reader::Named(&whole[..8]);
    assert_eq!(requests(start).await?, (view + 2, 1), "for the start of an id, whether any is kept and which");
    assert_eq!(requests(start).await?, (view + 1, 1), "and for each later one, which");
    Ok(())
}

/// The messages about many tasks are asked for in one request for each part of the ids and in none for each
/// task; for no ids nothing is asked.
#[tokio::test]
async fn a_client_asks_the_daemon_once_for_each_part_of_the_tasks_whose_messages_it_reads() -> Result<()> {
    let daemon = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
    let uuid = uuid::Uuid::new_v4();
    let hosted = ProjectGraph::ensure(daemon.context_async(DEFAULT_CONTEXT).await?, uuid, "alpha").await?;
    let ines = ops::ensure_principal(&hosted, "ines", "Ines", PrincipalKind::Human, None).await?;
    let mut tasks = Vec::new();
    for title in ["Cap the retry delay", "Log each retry"] {
        let task = CreateTask { title: title.into(), ..Default::default() };
        let task = ops::create_task(&hosted, ines, task).await?;
        let on_it = MessageContext { task_id: Some(task), ..Default::default() };
        ops::post_message(&hosted, ines, "Is it capped?", MessagePriority::Next, on_it).await?;
        tasks.push(task);
    }

    let (client, asked) = client_of(&daemon).await?;
    let alpha = ProjectGraph::open(client.context_async(DEFAULT_CONTEXT).await?, uuid).await?;
    let mut requests = Vec::new();
    for named in [BTreeSet::new(), tasks.iter().copied().collect(), nobodys(IDS_PER_READ - 1).chain(tasks).collect()] {
        let before = asked.in_all();
        let read: Vec<(PlacementView, MessageRoutingView)> = alpha.messages_about_any("task", &named).await?;
        requests.push((read.len(), asked.in_all() - before));
    }
    assert_eq!(requests, [(0, 0), (2, 1), (2, 2)], "the messages found and the requests made");
    Ok(())
}

/// Where many tasks are given together (`hold::message_counts_and_hold_reasons`), the messages about one on
/// hold are asked for once, so that its count holds the comment its reason is taken from whatever is written
/// meanwhile, and those about the tasks that are not on hold in a request of their own.
#[tokio::test]
async fn a_client_asks_the_daemon_once_for_the_messages_it_counts_and_takes_a_holds_reason_from() -> Result<()> {
    let daemon = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
    let uuid = uuid::Uuid::new_v4();
    let hosted = ProjectGraph::ensure(daemon.context_async(DEFAULT_CONTEXT).await?, uuid, "alpha").await?;
    let ines = ops::ensure_principal(&hosted, "ines", "Ines", PrincipalKind::Human, None).await?;
    let mut tasks = Vec::new();
    for title in ["Cap the retry delay", "Log each retry", "Name the page"] {
        tasks.push(ops::create_task(&hosted, ines, CreateTask { title: title.into(), ..Default::default() }).await?);
    }
    let [held, open, quiet] = tasks[..] else { panic!("three tasks: {tasks:?}") };
    for task in [held, open] {
        let on_it = MessageContext { task_id: Some(task), ..Default::default() };
        ops::post_message(&hosted, ines, "Is it capped?", MessagePriority::Next, on_it).await?;
    }
    hold::hold(&hosted, ines, held, "waits for the review").await?;

    let (client, asked) = client_of(&daemon).await?;
    let alpha = ProjectGraph::open(client.context_async(DEFAULT_CONTEXT).await?, uuid).await?;
    let on_hold = Some((2, Some("waits for the review".to_string())));
    let mut requests = Vec::new();
    for (listed, expected) in
        [(&[held][..], vec![on_hold.clone()]), (&[held, open, quiet], vec![on_hold, Some((1, None)), None])]
    {
        let mut views: Vec<TaskView> = Vec::new();
        for task in listed {
            views.push(alpha.get(*task).await?);
        }
        let before = (asked.in_all(), asked.times(held));
        let mut about = hold::message_counts_and_hold_reasons(&alpha, &views).await?;
        requests.push((asked.in_all() - before.0, asked.times(held) - before.1));
        let mut given = Vec::new();
        for task in listed {
            given.push(match about.remove(task) {
                Some(of_it) => Some((of_it.message_count, of_it.hold_reason?)),
                None => None,
            });
        }
        assert_eq!(given, expected, "each task's messages and the reason of its hold, none for one with none");
    }
    assert_eq!(requests, [(1, 1), (2, 1)], "the requests made, and those that name the task on hold");
    Ok(())
}

/// A task's move gathers what belongs to the task before it moves and once more after, and each time asks
/// once for the replies in all the threads about it, however many they are.
#[tokio::test]
async fn a_client_asks_the_daemon_once_for_the_replies_in_every_thread_of_a_task_it_moves() -> Result<()> {
    let daemon = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
    let (from, to) = (uuid::Uuid::new_v4(), uuid::Uuid::new_v4());
    let hosted = ProjectGraph::ensure(daemon.context_async(DEFAULT_CONTEXT).await?, from, "alpha").await?;
    ProjectGraph::ensure(daemon.context_async(DEFAULT_CONTEXT).await?, to, "beta").await?;
    let ines = ops::ensure_principal(&hosted, "ines", "Ines", PrincipalKind::Human, None).await?;
    let task = CreateTask { title: "Cap the retry delay".into(), ..Default::default() };
    let task = ops::create_task(&hosted, ines, task).await?;
    for text in ["Is it capped?", "Is it logged?"] {
        let on_it = MessageContext { task_id: Some(task), ..Default::default() };
        ops::post_message(&hosted, ines, text, MessagePriority::Next, on_it).await?;
    }

    let (client, asked) = client_of(&daemon).await?;
    let alpha = ProjectGraph::open(client.context_async(DEFAULT_CONTEXT).await?, from).await?;
    let folders = tempfile::tempdir()?;
    let paths = Paths { runtime_dir: folders.path().join("run"), data_dir: folders.path().join("data") };
    paths.ensure()?;
    let lock = MoveLock::take(&paths, || panic!("no other move holds the lock")).await?;
    let beta = Destination::named(&alpha, "beta", None).await?;
    let moved = task_move::place(&alpha, &[task], beta, lock).await?.make(&alpha, ines, None).await?.remove(0);
    assert_eq!(moved.brought.messages, 2);
    assert_eq!(asked.times_by("thread"), 2, "the replies to both comments, before the task moved and after");
    Ok(())
}

/// A comment a migration made on the task `task`, as the converter of a store leaves one: it names
/// `author`, who may never have written it, and carries the mark that says so.
async fn carried_over(graph: &ProjectGraph, author: EntityId, task: EntityId) -> Result<()> {
    let on_it = MessageContext { task_id: Some(task), ..Default::default() };
    let comment = ops::post_message(graph, author, "Waits for the vendor", MessagePriority::Next, on_it).await?;
    let comment: PlacementView = graph.get(comment).await?;
    let trx = graph.begin();
    trx.edit(&comment)?.add_components(Migrated { migration: "ankurah-0.10/hold-reason".into() }).await?;
    Ok(trx.commit().await?)
}

/// What the scopes of a principal's work are read from is asked for in four requests, for the relations
/// that say where tasks are worked, its messages, the tasks and the scopes, however many messages it
/// wrote: which of them a migration made is told by the messages themselves.
#[tokio::test]
async fn a_client_asks_the_daemon_nothing_more_for_the_messages_among_a_principals_work() -> Result<()> {
    let daemon = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
    let uuid = uuid::Uuid::new_v4();
    let hosted = ProjectGraph::ensure(daemon.context_async(DEFAULT_CONTEXT).await?, uuid, "alpha").await?;
    let ines = ops::ensure_principal(&hosted, "ines", "Ines", PrincipalKind::Human, None).await?;
    let task = CreateTask { title: "Cap the retry delay".into(), ..Default::default() };
    let task = ops::create_task(&hosted, ines, task).await?;

    let (client, asked) = client_of(&daemon).await?;
    let alpha = ProjectGraph::open(client.context_async(DEFAULT_CONTEXT).await?, uuid).await?;
    // The components' own registrations are asked for with the first message read, so that comes before.
    carried_over(&hosted, ines, task).await?;
    naming::Loaded::of(&alpha, &[ines]).await?;
    let mut requests = Vec::new();
    for _ in 0..2 {
        carried_over(&hosted, ines, task).await?;
        let on_it = MessageContext { task_id: Some(task), ..Default::default() };
        ops::post_message(&hosted, ines, "Is it capped?", MessagePriority::Next, on_it).await?;
        let before = asked.in_all();
        let loaded = naming::Loaded::of(&alpha, &[ines]).await?;
        requests.push((loaded.work().messages.len(), asked.in_all() - before));
    }
    assert_eq!(requests, [(3, 4), (5, 4)], "the messages read and the requests made");
    Ok(())
}

/// A comment a migration made is no work of the author it names, also where another process moves its
/// task to another project, and the comment with it, after a command has read the comment and before the
/// command has read all it needs: what it read of the comment holds the mark.
#[tokio::test]
async fn a_carried_comment_whose_task_moves_between_a_commands_reads_gives_its_author_no_scope() -> Result<()> {
    let daemon = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
    let (from, to) = (uuid::Uuid::new_v4(), uuid::Uuid::new_v4());
    let hosted = ProjectGraph::ensure(daemon.context_async(DEFAULT_CONTEXT).await?, from, "alpha").await?;
    ProjectGraph::ensure(daemon.context_async(DEFAULT_CONTEXT).await?, to, "beta").await?;
    let ines = ops::ensure_principal(&hosted, "ines", "Ines", PrincipalKind::Human, None).await?;
    let builder = ops::add_principal(&hosted, "builder", Some(AgentRole::Implementer), None, None, None, None).await?;
    let scope = CreateScope { title: "Replication".into(), ..Default::default() };
    let scope = ops::create_scope(&hosted, ines, scope).await?;
    let task = CreateTask { title: "Cap the retry delay".into(), scope: Some(scope), ..Default::default() };
    let task = ops::create_task(&hosted, ines, task).await?;
    carried_over(&hosted, builder, task).await?;
    let folders = tempfile::tempdir()?;
    let paths = Paths { runtime_dir: folders.path().join("run"), data_dir: folders.path().join("data") };
    paths.ensure()?;

    let (client, asked) = client_of(&daemon).await?;
    let alpha = ProjectGraph::open(client.context_async(DEFAULT_CONTEXT).await?, from).await?;
    let (reached, end) = asked.pause_after("by");
    let builders = [builder];
    let loaded = async {
        let loaded = naming::Loaded::of(&alpha, &builders).await;
        asked.take_back_pause();
        loaded
    };
    let moved = async {
        reached.await.expect("the command asks for more after its messages");
        let lock = MoveLock::take(&paths, || panic!("no other move holds the lock")).await?;
        let beta = Destination::named(&hosted, "beta", None).await?;
        let moved = task_move::place(&hosted, &[task], beta, lock).await?.make(&hosted, ines, None).await?.remove(0);
        end.send(()).expect("the command waits for its next read");
        anyhow::Ok(moved)
    };
    let (loaded, moved) = tokio::try_join!(loaded, moved)?;
    assert_eq!(moved.brought.messages, 1, "the comment moved with its task");
    assert_eq!(loaded.work().messages.len(), 1, "the command had read the comment before");
    assert_eq!(naming::scopes_of(builder, &loaded.work()), []);
    Ok(())
}
