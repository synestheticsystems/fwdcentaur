//! A graph's writes held to a connection (`fwd_core::project_graph`, `write_gate`): what the graph
//! answers for each way a commit can go, held against what the node that keeps the records has once
//! it is over, and which writes of which graphs the gate holds. The client's node and the server's
//! stand in this process, joined by what a socket would carry, where a commit can be refused, lost
//! on its way, or kept and its answer lost.

use ankurah::core::connector::{PeerSender, SendError};
use ankurah::error::MutationError;
use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::proto::{NodeMessage, NodeRequestBody, NodeResponse, NodeResponseBody};
use ankurah::{EntityId, Node, PermissiveAgent};
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;
use fwd_core::durable;
use fwd_core::model::{FormerId, FormerIdView};
use fwd_core::project_graph::{ProjectGraph, ProjectGraphError};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;
use uuid::Uuid;

type SqliteNode = Node<SqliteStorageEngine, PermissiveAgent>;

/// What becomes of the client's commit.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Commit {
    /// The server keeps it, and its answer arrives.
    Kept,
    /// The server refuses it, and its answer arrives.
    Refused,
    /// The connection is lost before the client's node asks whom to send it to, so it is sent to no
    /// one.
    SentToNoOne,
    /// The connection is lost while it is on its way to the server.
    LostOnItsWay,
    /// The server keeps it, and the connection is lost while the answer is on its way.
    KeptUnanswered,
}

/// What a gated graph answered a write.
#[derive(Debug, PartialEq)]
enum Answer {
    Saved,
    NotConnected,
    /// The commit's own error.
    Refused,
    /// The write may not have reached the server, with the commit's error inside it or without one.
    MayNotHaveReached {
        with_error: bool,
    },
}

impl Answer {
    fn of(written: Result<(), ProjectGraphError>) -> Answer {
        match written {
            Ok(()) => Answer::Saved,
            Err(ProjectGraphError::NotConnected) => Answer::NotConnected,
            Err(ProjectGraphError::Mutation(refused)) => {
                assert!(matches!(*refused, MutationError::General(_)), "not the server's refusal: {refused}");
                Answer::Refused
            }
            Err(ProjectGraphError::MayNotHaveReached(cause)) => {
                Answer::MayNotHaveReached { with_error: cause.is_some() }
            }
            Err(other) => panic!("{other}"),
        }
    }
}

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

/// A client's node and the server's, joined by a connection that goes as `commit` says at the
/// client's commit.
#[derive(Clone)]
struct Joined {
    client: SqliteNode,
    server: SqliteNode,
    commit: Commit,
    /// The number of the connection that is up, as a client counts its connections.
    up: Arc<Mutex<Option<u64>>>,
    /// The number of the one that is up once the commit is over.
    up_after: Option<u64>,
}

impl Joined {
    /// Joins a new client's node to `server`, its connections counted from `up` on.
    async fn to(server: &SqliteNode, up: Option<u64>, commit: Commit, up_after: Option<u64>) -> Result<Joined> {
        let client = Node::new(Arc::new(SqliteStorageEngine::open_in_memory().await?), PermissiveAgent::new());
        let joined = Joined { client, server: server.clone(), commit, up: Arc::new(Mutex::new(up)), up_after };
        let (to_server, mut asked) = mpsc::unbounded_channel();
        let (to_client, mut answered) = mpsc::unbounded_channel();
        let asking = joined.clone();
        tokio::spawn(async move {
            while let Some(message) = asked.recv().await {
                let joined = asking.clone();
                tokio::spawn(async move { joined.carry(message).await });
            }
        });
        let client = joined.client.clone();
        tokio::spawn(async move {
            while let Some(message) = answered.recv().await {
                let client = client.clone();
                tokio::spawn(async move { client.handle_message(message).await });
            }
        });
        let way = |to: &SqliteNode, messages| Box::new(Way { to: to.id, messages });
        joined.client.register_peer(server.presence().await?, way(server, to_server)).await?;
        server.register_peer(joined.client.presence().await?, way(&joined.client, to_client)).await?;
        joined.client.wait_ready().await?;
        Ok(joined)
    }

    /// Takes a message to the server, and a commit as `self.commit` says.
    async fn carry(&self, message: NodeMessage) -> Result<()> {
        let request = match &message {
            NodeMessage::Request { request, .. }
                if matches!(request.body, NodeRequestBody::CommitTransaction { .. }) =>
            {
                request
            }
            _ => return self.server.handle_message(message).await,
        };
        match self.commit {
            // One that was to be sent to no one and is sent all the same is kept, which the test then sees.
            Commit::Kept | Commit::SentToNoOne => {
                self.server.handle_message(message).await?;
                self.count();
            }
            Commit::Refused => {
                let body = NodeResponseBody::Error("refused".into());
                let answer = NodeResponse { request_id: request.id.clone(), from: request.to, to: request.from, body };
                self.count();
                self.client.handle_message(NodeMessage::Response(answer)).await?;
            }
            Commit::LostOnItsWay => self.lose(),
            Commit::KeptUnanswered => {
                // The answer is still on its way once the server has handled the commit, since the test
                // runs on one thread and waits nowhere before the connection is lost.
                self.server.handle_message(message).await?;
                self.lose();
            }
        }
        Ok(())
    }

    /// Loses the connection as a client does: its node forgets the server, and the count goes on.
    fn lose(&self) {
        self.client.deregister_peer(self.server.id);
        self.count();
    }

    fn count(&self) {
        *self.up.lock().expect("no test panicked holding it") = self.up_after;
    }

    /// The gate: the connection that is up, which is lost right after it is first asked for where the
    /// commit is to be sent to no one.
    fn gate(&self) -> impl Fn() -> Option<u64> + Send + Sync + 'static {
        let joined = self.clone();
        move || {
            let up = *joined.up.lock().expect("no test panicked holding it");
            if joined.commit == Commit::SentToNoOne && up.is_some() && up != joined.up_after {
                joined.lose();
            }
            up
        }
    }
}

/// Writes one small record through `graph`.
async fn write(graph: &ProjectGraph) -> Result<(), ProjectGraphError> {
    let trx = graph.begin();
    let former = FormerId { project: graph.project(), former: "written".into(), record: EntityId::random() };
    trx.create(&former).await?;
    trx.commit().await
}

/// Each way a commit can go, by the connection that is up before it and the one that is up after it:
/// what the gated graph answers, and whether the server has the record. The graph calls a write saved
/// only where the server has it, and says that nothing was sent only where nothing was.
#[tokio::test]
async fn a_gated_graph_calls_a_write_saved_only_when_one_connection_was_up_throughout() -> Result<()> {
    let may_not = |with_error| Answer::MayNotHaveReached { with_error };
    let (one, another, none) = (Some(1), Some(2), None);
    let ways = [
        // Not connected: the commit is not tried.
        (none, Commit::SentToNoOne, none, Answer::NotConnected, false),
        (one, Commit::Kept, one, Answer::Saved, true),
        // The commit succeeds in the client's memory alone.
        (one, Commit::SentToNoOne, none, may_not(false), false),
        (one, Commit::SentToNoOne, another, may_not(false), false),
        (one, Commit::Refused, one, Answer::Refused, false),
        (one, Commit::Refused, none, may_not(true), false),
        (one, Commit::Refused, another, may_not(true), false),
        (one, Commit::LostOnItsWay, none, may_not(true), false),
        (one, Commit::KeptUnanswered, none, may_not(true), true),
        (one, Commit::KeptUnanswered, another, may_not(true), true),
        // The commit ends as the connection is lost, before the client has counted that.
        (one, Commit::KeptUnanswered, one, may_not(true), true),
    ];
    for (up, commit, up_after, answer, kept) in ways {
        let way = format!("{commit:?}, with {up:?} up before it and {up_after:?} after");
        let server = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
        let uuid = Uuid::new_v4();
        let hosted = ProjectGraph::ensure(server.context_async(DEFAULT_CONTEXT).await?, uuid, "alpha").await?;
        let joined = Joined::to(&server, up, commit, up_after).await?;
        let graph = ProjectGraph::open(joined.client.context_async(DEFAULT_CONTEXT).await?, uuid).await?;

        assert_eq!(Answer::of(write(&graph.with_write_gate(joined.gate())).await), answer, "{way}");
        assert_eq!(hosted.all::<FormerIdView>().await?.len(), usize::from(kept), "the server's records: {way}");
    }
    Ok(())
}

/// The gate holds a project's new name as it holds a transaction, and it holds the writes of the graph
/// that a gated graph gives of another project; a graph of the same node made without it is held to
/// nothing.
#[tokio::test]
async fn the_gate_holds_a_projects_renaming_and_the_graphs_the_gated_graph_gives() -> Result<()> {
    let node = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
    let context = node.context_async(DEFAULT_CONTEXT).await?;
    let alpha = ProjectGraph::ensure(context.clone(), Uuid::new_v4(), "alpha").await?;
    let beta = ProjectGraph::ensure(context, Uuid::new_v4(), "beta").await?;
    let names = async || {
        let mut names: Vec<String> = alpha.projects().await?.into_iter().map(|project| project.name).collect();
        names.sort();
        anyhow::Ok(names)
    };

    let up = Arc::new(Mutex::new(None));
    let gate = up.clone();
    let gated = alpha.clone().with_write_gate(move || *gate.lock().expect("no test panicked holding it"));
    let of_beta = gated.projects().await?.into_iter().find(|project| project.name == "beta").expect("beta is listed");
    let gated_beta = gated.graph_of_project(&of_beta);
    assert_eq!(Answer::of(gated.rename("gamma").await), Answer::NotConnected);
    assert_eq!(Answer::of(write(&gated_beta).await), Answer::NotConnected);
    assert_eq!(names().await?, ["alpha", "beta"]);
    assert!(beta.all::<FormerIdView>().await?.is_empty());

    write(&beta).await?;
    *up.lock().expect("no test panicked holding it") = Some(1);
    gated.rename("gamma").await?;
    write(&gated_beta).await?;
    assert_eq!(names().await?, ["beta", "gamma"]);
    assert_eq!(beta.all::<FormerIdView>().await?.len(), 2);
    Ok(())
}
