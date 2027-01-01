//! A graph's writes held to a connection (`fwd_core::project_graph`, `write_gate`): what the graph
//! answers for each way a commit can go, held against what the node that keeps the records has once
//! it is over and what the client would show; which writes of which graphs the gate holds; and that
//! nothing more is written once the client may hold a change that no other node has. The client's node and the server's
//! stand in this process, joined by what a socket would carry, where a commit can be refused, lost
//! on its way, or kept and its answer lost.

use ankurah::core::connector::{PeerSender, SendError};
use ankurah::error::MutationError;
use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::proto::{NodeMessage, NodeRequestBody, NodeResponse, NodeResponseBody};
use ankurah::signals::Peek;
use ankurah::{EntityId, Node, PermissiveAgent};
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;
use fwd_core::durable;
use fwd_core::model::{FormerId, FormerIdView, PrincipalKind, RelationView};
use fwd_core::ops;
use fwd_core::project_graph::{ProjectGraph, ProjectGraphError};
use std::sync::atomic::{AtomicUsize, Ordering};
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
    /// Nothing more is written.
    Stopped,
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
            Err(ProjectGraphError::WritesStopped) => Answer::Stopped,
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
        joined.connect().await?;
        joined.client.wait_ready().await?;
        Ok(joined)
    }

    /// Joins the two nodes, for the first time or again.
    async fn connect(&self) -> Result<()> {
        let (to_server, mut asked) = mpsc::unbounded_channel();
        let (to_client, mut answered) = mpsc::unbounded_channel();
        let asking = self.clone();
        tokio::spawn(async move {
            while let Some(message) = asked.recv().await {
                let joined = asking.clone();
                tokio::spawn(async move { joined.carry(message).await });
            }
        });
        let client = self.client.clone();
        tokio::spawn(async move {
            while let Some(message) = answered.recv().await {
                let client = client.clone();
                tokio::spawn(async move { client.handle_message(message).await });
            }
        });
        let way = |to: &SqliteNode, messages| Box::new(Way { to: to.id, messages });
        self.server.deregister_peer(self.client.id);
        self.client.register_peer(self.server.presence().await?, way(&self.server, to_server)).await?;
        self.server.register_peer(self.client.presence().await?, way(&self.client, to_client)).await?;
        Ok(())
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
/// only where the server has it, and says that nothing was sent only where nothing was. Where the
/// commit succeeded and may have reached no one, the client shows the record all the same, and that
/// way alone ends its writes.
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
        let told = Arc::new(AtomicUsize::new(0));
        let on_shut = told.clone();
        let graph = ProjectGraph::open(joined.client.context_async(DEFAULT_CONTEXT).await?, uuid)
            .await?
            .with_write_gate(joined.gate(), move || {
                on_shut.fetch_add(1, Ordering::Relaxed);
            });
        let shown = graph.query_all::<FormerIdView>()?;
        shown.wait_initialized().await?;

        assert_eq!(Answer::of(write(&graph).await), answer, "{way}");
        assert_eq!(hosted.all::<FormerIdView>().await?.len(), usize::from(kept), "the server's records: {way}");
        let stops = answer == may_not(false);
        if stops {
            assert_eq!(shown.peek().len(), 1, "what the client shows: {way}");
        }
        assert_eq!(told.load(Ordering::Relaxed), usize::from(stops), "told that writing stopped: {way}");
        let next = Answer::of(graph.write(async { Ok(()) }).await);
        assert_eq!(next, if stops { Answer::Stopped } else { Answer::Saved }, "the next operation: {way}");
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
    let gated = alpha.clone().with_write_gate(move || *gate.lock().expect("no test panicked holding it"), || {});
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

/// A person puts a task in a scope, the connection is lost as the change is sent, and it comes back.
/// The server does not have the change, and the client shows it. Asked again, the operation finds the
/// task in the scope already and commits nothing, so that by itself it would answer that the change is
/// made: run through the graph it is refused, without having begun.
#[tokio::test]
async fn an_operation_that_would_find_a_change_only_the_client_has_is_refused() -> Result<()> {
    let server = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
    let uuid = Uuid::new_v4();
    let hosted = ProjectGraph::ensure(server.context_async(DEFAULT_CONTEXT).await?, uuid, "alpha").await?;
    let by = ops::ensure_principal(&hosted, "person", "Person", PrincipalKind::Human, None).await?;
    let scope = ops::CreateScope { title: "Docs".into(), ..Default::default() };
    let scope = ops::create_scope(&hosted, by, scope).await?;
    let task = ops::create_task(&hosted, by, ops::CreateTask { title: "Move me".into(), ..Default::default() }).await?;

    let joined = Joined::to(&server, Some(1), Commit::SentToNoOne, Some(2)).await?;
    let graph = ProjectGraph::open(joined.client.context_async(DEFAULT_CONTEXT).await?, uuid)
        .await?
        .with_write_gate(joined.gate(), || {});
    let shown = graph.query_all::<RelationView>()?;
    shown.wait_initialized().await?;
    let change = || ops::change_scopes(&graph, by, task, std::slice::from_ref(&scope), &[]);
    let answer = |changed: Result<()>| {
        Answer::of(changed.map_err(|e| e.downcast::<ProjectGraphError>().expect("the graph's own answer")))
    };

    assert_eq!(answer(graph.write(change()).await), Answer::MayNotHaveReached { with_error: false });
    joined.connect().await?;
    assert_eq!(ops::worked_in(&hosted, task).await?, [], "the server has the change");
    assert_eq!(shown.peek().len(), 1, "the client shows the change");
    assert_eq!(ops::worked_in(&graph, task).await?, [scope], "the client's reads answer with the change");

    assert_eq!(answer(change().await), Answer::Saved, "by itself the operation no longer ends without a commit");
    let mut begun = false;
    let again = graph.write(async {
        begun = true;
        change().await
    });
    assert_eq!(answer(again.await), Answer::Stopped);
    assert!(!begun, "the operation began");
    Ok(())
}

/// Once the gate is shut, no commit passes it, on a new connection or the old one, also of an
/// operation run by itself, of a renaming, and of the graph of another project that the gated graph
/// gave before.
#[tokio::test]
async fn once_shut_the_gate_refuses_every_commit_of_the_graphs_that_share_it() -> Result<()> {
    let node = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
    let context = node.context_async(DEFAULT_CONTEXT).await?;
    let alpha = ProjectGraph::ensure(context.clone(), Uuid::new_v4(), "alpha").await?;
    let beta = ProjectGraph::ensure(context, Uuid::new_v4(), "beta").await?;
    // Another connection is up each time the gate asks, until `up` is held still.
    let (up, still) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(1)));
    let (count, step) = (up.clone(), still.clone());
    let gated = alpha
        .clone()
        .with_write_gate(move || Some(count.fetch_add(step.load(Ordering::Relaxed), Ordering::Relaxed) as u64), || {});
    let of_beta = gated.projects().await?.into_iter().find(|project| project.name == "beta").expect("beta is listed");
    let gated_beta = gated.graph_of_project(&of_beta);

    assert_eq!(Answer::of(write(&gated).await), Answer::MayNotHaveReached { with_error: false });
    still.store(0, Ordering::Relaxed);
    assert_eq!(Answer::of(write(&gated).await), Answer::Stopped);
    assert_eq!(Answer::of(gated.rename("gamma").await), Answer::Stopped);
    assert_eq!(Answer::of(write(&gated_beta).await), Answer::Stopped);
    assert_eq!(Answer::of(gated_beta.write(async { Ok(()) }).await), Answer::Stopped);
    assert_eq!(alpha.all::<FormerIdView>().await?.len(), 1);
    assert!(beta.all::<FormerIdView>().await?.is_empty());
    Ok(())
}

/// A graph whose writes are held to no connection, as the daemon's page has: a commit that the lost
/// connection sent to no one is answered as it always was, and the next operation runs.
#[tokio::test]
async fn a_graph_without_a_gate_runs_every_operation_whatever_became_of_the_one_before() -> Result<()> {
    let server = durable::open(SqliteStorageEngine::open_in_memory().await?).await?;
    let uuid = Uuid::new_v4();
    let hosted = ProjectGraph::ensure(server.context_async(DEFAULT_CONTEXT).await?, uuid, "alpha").await?;
    let joined = Joined::to(&server, Some(1), Commit::Kept, Some(1)).await?;
    let graph = ProjectGraph::open(joined.client.context_async(DEFAULT_CONTEXT).await?, uuid).await?;
    let sent_to_no_one = async {
        let trx = graph.begin();
        let former = FormerId { project: graph.project(), former: "written".into(), record: EntityId::random() };
        trx.create(&former).await?;
        joined.lose();
        trx.commit().await
    };
    assert_eq!(Answer::of(graph.write(sent_to_no_one).await), Answer::Saved);
    assert!(hosted.all::<FormerIdView>().await?.is_empty(), "the server has the first record");
    joined.connect().await?;
    assert_eq!(Answer::of(graph.write(write(&graph)).await), Answer::Saved);
    assert_eq!(hosted.all::<FormerIdView>().await?.len(), 1, "the server has the second");
    Ok(())
}

/// What a person reads where a change may not have been saved, of either kind, and where nothing more
/// is: each sends them to load the page again, and none to look at what the page shows before that.
#[test]
fn a_person_is_told_to_reload_the_page_before_they_look() {
    let lost = MutationError::General("the answer was lost".into());
    for cause in [None, Some(Box::new(lost))] {
        assert!(ProjectGraphError::MayNotHaveReached(cause)
            .to_string()
            .ends_with("reload the page, then look before sending it again"));
    }
    assert!(ProjectGraphError::WritesStopped.to_string().contains("until it is reloaded"));
}
