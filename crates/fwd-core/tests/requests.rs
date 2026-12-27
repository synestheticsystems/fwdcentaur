//! What a client's read of a record costs in requests to the daemon, as a command's node and a
//! page's are clients: one, for a record of its project read by its id (`ProjectGraph::get`),
//! whether the read names one component of it or several. Every trip more is paid by each record a
//! command or a page reads so. The client's node and the daemon's stand in this process, joined by
//! what a socket would carry, where the requests can be counted.

use ankurah::core::connector::{PeerSender, SendError};
use ankurah::proto::NodeMessage;
use ankurah::{policy::DEFAULT_CONTEXT, EntityId, Node, PermissiveAgent};
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;
use fwd_core::durable;
use fwd_core::intentions::{self, IntentionParts};
use fwd_core::model::{PlacementView, PrincipalKind, TaskView};
use fwd_core::ops::{self, CreateTask};
use fwd_core::project_graph::ProjectGraph;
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
