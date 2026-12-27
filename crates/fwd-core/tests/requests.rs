//! What a client's read of a record costs in requests to the daemon, as a command's node and a
//! page's are clients: one, for a record of its project read by its id (`ProjectGraph::get`),
//! whether the read names one component of it or several, one for a record that another cites,
//! whichever kind it proves to be (`ProjectGraph::follow_any`), one for an id a page looks for among
//! the former ids (`ProjectGraph::renumbered_own_first`) and one more until it has learned that the
//! node keeps any, and one for each part of the records whose messages it reads together
//! (`ProjectGraph::messages_about_any`), as a task's move reads the replies in its threads. Every trip
//! more is paid by each record a command or a page reads so. The client's node and the daemon's stand
//! in this process, joined by what a socket would carry, where the requests can be counted.

#[path = "common/highlight.rs"]
mod highlight;
#[path = "common/nobodys.rs"]
mod nobodys;

use ankurah::core::connector::{PeerSender, SendError};
use ankurah::proto::NodeMessage;
use ankurah::{policy::DEFAULT_CONTEXT, EntityId, Node, PermissiveAgent};
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;
use fwd_core::durable;
use fwd_core::intentions::{self, IntentionParts};
use fwd_core::memories::{self, Actor, NewMemory};
use fwd_core::model::{
    FormerId, FormerIdView, MessagePriority, MessageRoutingView, PlacementView, PrincipalKind, RelationKind,
    StoredRelationKind, TaskView,
};
use fwd_core::ops::{self, CreateDecision, CreateScope, CreateTask, MessageContext};
use fwd_core::project::Paths;
use fwd_core::project_graph::{Followed, ProjectGraph, Referent, IDS_PER_READ};
use fwd_core::task_move::{self, Destination, MoveLock};
use fwd_core::working_set::Holder;
use nobodys::nobodys;
use serde_json::json;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;

type SqliteNode = Node<SqliteStorageEngine, PermissiveAgent>;

/// One node's way to the other, `to`.
#[derive(Clone)]
struct Way {
    to: EntityId,
    messages: mpsc::UnboundedSender<NodeMessage>,
}

impl PeerSender for Way {
    fn send_message(&self, message: NodeMessage) -> Result<(), SendError> {
        self.messages.send(message).map_err(|_| SendError::ConnectionClosed)
    }

    fn recipient_node_id(&self) -> EntityId {
        self.to
    }

    fn cloned(&self) -> Box<dyn PeerSender> {
        Box::new(self.clone())
    }
}

/// What a client has asked the daemon for, one text for each request: whatever a request asks, a record
/// by its id or the records a query selects, its text holds each id it names.
#[derive(Clone, Default)]
struct Asked(Arc<Mutex<Vec<String>>>);

impl Asked {
    fn hear(&self, message: &NodeMessage) {
        if let NodeMessage::Request { request, .. } = message {
            self.0.lock().expect("no test panicked holding it").push(format!("{:?}", request.body));
        }
    }

    /// How many requests the daemon has been sent.
    fn in_all(&self) -> usize {
        self.0.lock().expect("no test panicked holding it").len()
    }

    /// How many requests to the daemon have selected records by the property `label`.
    fn times_by(&self, label: &str) -> usize {
        let named = format!("label: {label:?}");
        self.0.lock().expect("no test panicked holding it").iter().filter(|asked| asked.contains(&named)).count()
    }

    /// How many requests to the daemon have named `id`.
    fn times(&self, id: EntityId) -> usize {
        let id = id.to_base64();
        self.0.lock().expect("no test panicked holding it").iter().filter(|asked| asked.contains(&id)).count()
    }
}

/// A way to `node`, which takes each message sent on it once `hear` has heard it.
fn way_to(node: &SqliteNode, hear: impl Fn(&NodeMessage) + Send + 'static) -> Box<Way> {
    let (messages, mut sent) = mpsc::unbounded_channel();
    let taking = node.clone();
    tokio::spawn(async move {
        while let Some(message) = sent.recv().await {
            hear(&message);
            let node = taking.clone();
            tokio::spawn(async move { node.handle_message(message).await });
        }
    });
    Box::new(Way { to: node.id, messages })
}

/// Joins `client` to `daemon`, and gives what it asks the daemon for from then on.
async fn join(client: &SqliteNode, daemon: &SqliteNode) -> Result<Asked> {
    let asked = Asked::default();
    let heard = asked.clone();
    client.register_peer(daemon.presence().await?, way_to(daemon, move |message| heard.hear(message))).await?;
    daemon.register_peer(client.presence().await?, way_to(client, |_| ())).await?;
    client.wait_ready().await?;
    Ok(asked)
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

    let client = Node::new(Arc::new(SqliteStorageEngine::open_in_memory().await?), PermissiveAgent::new());
    let asked = join(&client, &daemon).await?;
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
/// ids.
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

    let client = Node::new(Arc::new(SqliteStorageEngine::open_in_memory().await?), PermissiveAgent::new());
    let asked = join(&client, &daemon).await?;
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
    let nobodys = EntityId::random();
    assert!(matches!(alpha.follow_any(nobodys).await?, Followed::NotHeld));
    assert_eq!(asked.times(nobodys), 2, "an id nothing holds, and then the former ids");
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
    let client = Node::new(Arc::new(SqliteStorageEngine::open_in_memory().await?), PermissiveAgent::new());
    let asked = join(&client, &daemon).await?;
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

    let client = Node::new(Arc::new(SqliteStorageEngine::open_in_memory().await?), PermissiveAgent::new());
    let asked = join(&client, &daemon).await?;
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

/// A task's move asks once for the replies in all the threads about it, however many they are.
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

    let client = Node::new(Arc::new(SqliteStorageEngine::open_in_memory().await?), PermissiveAgent::new());
    let asked = join(&client, &daemon).await?;
    let alpha = ProjectGraph::open(client.context_async(DEFAULT_CONTEXT).await?, from).await?;
    let folders = tempfile::tempdir()?;
    let paths = Paths { runtime_dir: folders.path().join("run"), data_dir: folders.path().join("data") };
    paths.ensure()?;
    let lock = MoveLock::take(&paths, || panic!("no other move holds the lock")).await?;
    let beta = Destination::named(&alpha, "beta", None).await?;
    let moved = task_move::place(&alpha, &[task], beta, lock).await?.make(&alpha, ines, None).await?.remove(0);
    assert_eq!(moved.brought.messages, 2);
    assert_eq!(asked.times_by("thread"), 1, "the replies to both comments");
    Ok(())
}
