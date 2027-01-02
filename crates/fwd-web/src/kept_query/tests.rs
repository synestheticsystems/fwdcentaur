//! A page on a node of its own, connected to a server's node as the page's socket connects it, and the
//! server's refusal of the live queries the page asks for when the connection is back.

use super::{given_up, wait_within, GivenUp, KeptQuery};
use crate::app::{connection_mark, reload_bar};
use ankurah::core::connector::{PeerSender, SendError};
use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::proto::{NodeMessage, NodeRequestBody, NodeResponse, NodeResponseBody};
use ankurah::signals::Peek;
use ankurah::{EntityId, Node, PermissiveAgent};
use ankurah_commons::records::{Title, TitleView};
use ankurah_storage_sqlite::SqliteStorageEngine;
use any_spawner::Executor;
use futures::channel::mpsc::{unbounded, UnboundedReceiver, UnboundedSender};
use futures::{FutureExt, StreamExt};
use fwd_core::model::{PrincipalKind, ScopeView};
use fwd_core::ops;
use fwd_core::project_graph::ProjectGraph;
use leptos::prelude::*;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::task::JoinHandle;

type Peer = Node<SqliteStorageEngine, PermissiveAgent>;

thread_local! {
    static SLEPT: RefCell<Vec<i32>> = const { RefCell::new(Vec::new()) };
}

/// The page's sleep in a test, over at the page's next turn, so that what the page shows meanwhile can be
/// looked at: how long it was to last is kept for the test to read.
pub(super) async fn sleep_ms(ms: i32) {
    SLEPT.with_borrow_mut(|slept| slept.push(ms));
    tokio::task::yield_now().await;
}

/// A chance from 0 to 1, as the browser gives the page one.
pub(super) fn random() -> f64 {
    uuid::Uuid::new_v4().as_u128() as f64 / u128::MAX as f64
}

/// What becomes of the page's askings for live queries.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Askings {
    Answered,
    /// Each is answered with an error, as by a server that fails at it.
    Refused,
    /// None has an answer.
    #[cfg(feature = "cloud")]
    Unanswered,
}

/// The page's end of the connection, which gives the server the page's askings or does with them as
/// `askings` says.
struct ToServer {
    server: EntityId,
    requests: UnboundedSender<NodeMessage>,
    answers: UnboundedSender<NodeMessage>,
    askings: Arc<Mutex<Askings>>,
}

impl PeerSender for ToServer {
    fn send_message(&self, message: NodeMessage) -> Result<(), SendError> {
        let asking = match &message {
            NodeMessage::Request { request, .. } if matches!(request.body, NodeRequestBody::SubscribeQuery { .. }) => {
                Some(request)
            }
            _ => None,
        };
        let sent = match (asking, *self.askings.lock().unwrap()) {
            #[cfg(feature = "cloud")]
            (Some(_), Askings::Unanswered) => Ok(()),
            (Some(request), Askings::Refused) => self.answers.unbounded_send(NodeMessage::Response(NodeResponse {
                request_id: request.id.clone(),
                from: self.server,
                to: request.from,
                body: NodeResponseBody::Error("the server is starting".into()),
            })),
            _ => self.requests.unbounded_send(message),
        };
        sent.map_err(|_| SendError::ConnectionClosed)
    }

    fn recipient_node_id(&self) -> EntityId {
        self.server
    }

    fn cloned(&self) -> Box<dyn PeerSender> {
        Box::new(ToServer {
            server: self.server,
            requests: self.requests.clone(),
            answers: self.answers.clone(),
            askings: self.askings.clone(),
        })
    }
}

/// The server's end of the connection.
#[derive(Clone)]
struct ToPage(EntityId, UnboundedSender<NodeMessage>);

impl PeerSender for ToPage {
    fn send_message(&self, message: NodeMessage) -> Result<(), SendError> {
        self.1.unbounded_send(message).map_err(|_| SendError::ConnectionClosed)
    }

    fn recipient_node_id(&self) -> EntityId {
        self.0
    }

    fn cloned(&self) -> Box<dyn PeerSender> {
        Box::new(self.clone())
    }
}

/// A server with one project, and a page open on it.
pub struct Hosted {
    server: Peer,
    page: Peer,
    askings: Arc<Mutex<Askings>>,
    connection: Vec<JoinHandle<()>>,
    /// The project on the server, and the person who works there.
    pub project: ProjectGraph,
    pub person: EntityId,
    /// The project on the page.
    pub graph: ProjectGraph,
}

impl Hosted {
    pub async fn open() -> anyhow::Result<Hosted> {
        // One executor serves all the tests of the process, so another may have set it already.
        let _ = Executor::init_futures_executor();
        let server = Node::new_durable(Arc::new(SqliteStorageEngine::open_in_memory().await?), PermissiveAgent::new());
        server.wait_ready().await?;
        let on_server = server.context_async(DEFAULT_CONTEXT).await?;
        // A server of fwd's has the Commons' components before any page joins it (`durable` in fwd-core,
        // which the page's build of fwd-core leaves out); these pages read `Title` alone of them. Were a
        // scope made later the first use of it on the server, its definition would reach the page while the
        // page installs its own, and Ankurah gives a query up when that installation meets the other.
        on_server.resolve_model_id::<Title>().await?;
        let id = uuid::Uuid::new_v4();
        let project = ProjectGraph::ensure(on_server, id, "alpha").await?;
        let person = ops::ensure_principal(&project, "person", "Person", PrincipalKind::Human, None).await?;
        let page = Node::new(Arc::new(SqliteStorageEngine::open_in_memory().await?), PermissiveAgent::new());
        let askings = Arc::new(Mutex::new(Askings::Answered));
        let connection = connect(&server, &page, &askings).await?;
        page.wait_ready().await?;
        let graph = ProjectGraph::open(page.context_async(DEFAULT_CONTEXT).await?, id).await?;
        Ok(Hosted { server, page, askings, connection, project, person, graph })
    }

    /// Ends the connection, has `meanwhile` done on the server, and connects the page again, whose
    /// `askings` fare as that says.
    pub async fn come_back(&mut self, meanwhile: &str, askings: Askings) -> anyhow::Result<()> {
        self.connection.drain(..).for_each(|end| end.abort());
        self.page.deregister_peer(self.server.id);
        self.server.deregister_peer(self.page.id);
        self.write(meanwhile).await?;
        self.askings_are(askings);
        self.connection = connect(&self.server, &self.page, &self.askings).await?;
        Ok(())
    }

    /// The page's askings are `askings` from now on.
    pub fn askings_are(&self, askings: Askings) {
        *self.askings.lock().unwrap() = askings;
    }

    /// Makes the scope `title` on the server.
    pub async fn write(&self, title: &str) -> anyhow::Result<EntityId> {
        let scope = ops::CreateScope { title: title.into(), ..Default::default() };
        ops::create_scope(&self.project, self.person, scope).await
    }
}

impl Drop for Hosted {
    /// The page's queries are gone by now, and what asked for them again goes with a last turn: left to the
    /// end of the thread, it would close its query after the nodes' runtime has ended.
    fn drop(&mut self) {
        Executor::poll_local();
    }
}

async fn connect(server: &Peer, page: &Peer, askings: &Arc<Mutex<Askings>>) -> anyhow::Result<Vec<JoinHandle<()>>> {
    let (requests, to_server) = unbounded();
    let (answers, to_page) = unbounded();
    let askings = askings.clone();
    let ends = vec![deliver(server.clone(), to_server), deliver(page.clone(), to_page)];
    server.register_peer(page.presence().await?, Box::new(ToPage(page.id, answers.clone()))).await?;
    let to_server = ToServer { server: server.id, requests, answers, askings };
    page.register_peer(server.presence().await?, Box::new(to_server)).await?;
    Ok(ends)
}

/// Hands each message to `node` as it arrives, none waiting for the one before it to be dealt with.
fn deliver(node: Peer, mut messages: UnboundedReceiver<NodeMessage>) -> JoinHandle<()> {
    tokio::spawn(async move {
        while let Some(message) = messages.next().await {
            let node = node.clone();
            tokio::spawn(async move {
                let _ = node.handle_message(message).await;
            });
        }
    })
}

/// Runs the page until `so` holds, which `what` names.
pub async fn until(what: &str, so: impl Fn() -> bool) {
    let started = Instant::now();
    while !so() {
        assert!(started.elapsed() < Duration::from_secs(60), "never so: {what}");
        Executor::poll_local();
        tokio::task::yield_now().await;
    }
}

fn titles(scopes: &KeptQuery<(ScopeView, TitleView)>) -> BTreeSet<String> {
    scopes.peek().iter().map(|(_, title)| title.title().expect("a title")).collect()
}

/// Runs the page until the server's first answer to the list is taken in whole, and holds that the list is
/// then `title` alone. The row shows before that: Ankurah ends a query's opening after it, and clears the
/// query's error as it does, so that a refusal told in between would be forgotten.
async fn loaded_with(scopes: &KeptQuery<(ScopeView, TitleView)>, title: &str) -> anyhow::Result<()> {
    until("the list loads", || scopes.wait_durable_answered().now_or_never().is_some()).await;
    // Over already, and says why where the query was given up.
    scopes.wait_durable_answered().await?;
    assert_eq!(titles(scopes), [title.to_string()].into());
    Ok(())
}

/// The bar of a page that holds nothing unsaved and has seen no newer build.
fn bar() -> String {
    Owner::new().with(|| reload_bar(ArcRwSignal::new(false), given_up(), ArcRwSignal::new(None)).to_html())
}

/// Two pages that the server refuses together each ask it again at a moment of their own, somewhere in the
/// longer half of the wait, and neither ever waits longer than that.
#[test]
fn a_wait_is_part_of_its_longest_by_chance() {
    assert_eq!([0.0, 0.5, 1.0].map(|chance| wait_within(30_000, chance)), [15_000, 22_500, 30_000]);
    let waits: BTreeSet<i32> = (0..50).map(|_| wait_within(30_000, random())).collect();
    assert!(waits.len() > 25, "{waits:?}");
}

/// What the header shows while the page's socket is up.
fn header() -> String {
    Owner::new().with(|| connection_mark(|| "Connected".to_string()).to_html())
}

/// The server fails at a list as the page asks for it again after a return, once: the page asks again by
/// itself, and the list then holds what was made while the connection was lost, and what is made after.
#[cfg(feature = "cloud")]
#[tokio::test]
async fn a_list_the_server_refused_at_a_return_is_asked_for_again_and_follows() -> anyhow::Result<()> {
    let mut hosted = Hosted::open().await?;
    hosted.write("Before").await?;
    let scopes = KeptQuery::new(hosted.graph.query_all::<(ScopeView, TitleView)>()?);
    loaded_with(&scopes, "Before").await?;
    assert_eq!(given_up().get_untracked(), GivenUp::default());

    hosted.come_back("While away", Askings::Refused).await?;
    until("Ankurah gives the list up", || scopes.error().peek().is_some()).await;
    assert_eq!(titles(&scopes), ["Before".to_string()].into(), "the list keeps what it held");
    hosted.askings_are(Askings::Answered);
    until("the list follows again", || titles(&scopes).contains("While away")).await;
    hosted.write("After").await?;
    until("a change made since arrives", || titles(&scopes).contains("After")).await;
    until("nothing is given up", || given_up().get_untracked() == GivenUp::default()).await;
    assert!(!scopes.is_behind());
    assert!(header().contains(">Connected<"), "{}", header());
    Ok(())
}

/// The server goes on refusing: the page asks again after waits that grow to a bound, its header does not
/// say that it is connected, and the bar says that it may be out of date and how to get it back. The bar
/// goes when the server answers after all, and with the list when its view is closed.
#[cfg(feature = "cloud")]
#[tokio::test]
async fn a_list_the_server_goes_on_refusing_raises_the_bar_until_it_answers() -> anyhow::Result<()> {
    let mut hosted = Hosted::open().await?;
    let scopes = KeptQuery::new(hosted.graph.query_all::<(ScopeView, TitleView)>()?);
    scopes.wait_durable_answered().await?;
    assert!(!bar().contains("reload-bar"), "{}", bar());

    hosted.come_back("While away", Askings::Refused).await?;
    until("seven askings", || SLEPT.with_borrow(Vec::len) > 7).await;
    let longest = [1_000, 2_000, 4_000, 8_000, 16_000, 30_000, 30_000];
    SLEPT.with_borrow(|slept| {
        for (slept, longest) in slept.iter().zip(longest) {
            assert!((longest / 2..=longest).contains(slept), "{slept} ms of {longest}");
        }
        assert_ne!(slept[..7], longest, "no wait is left to chance");
    });
    assert!(scopes.is_behind());
    assert!(header().contains(">Connecting<"), "{}", header());
    for said in ["some of it could not be loaded", "It keeps trying", "reload the page", "Reload page</button>"] {
        assert!(bar().contains(said), "no `{said}`: {}", bar());
    }

    hosted.askings_are(Askings::Answered);
    until("the bar goes", || !bar().contains("reload-bar")).await;
    assert!(titles(&scopes).contains("While away"));

    hosted.come_back("Away again", Askings::Refused).await?;
    until("the bar stands again", || bar().contains("This page may be out of date")).await;
    drop(scopes);
    until("the bar goes with the list", || !bar().contains("reload-bar")).await;
    Ok(())
}

/// The daemon's page is as it was: it asks for nothing again, and its header and its bar say nothing of
/// it.
#[cfg(not(feature = "cloud"))]
#[tokio::test]
async fn a_daemons_page_asks_for_nothing_again() -> anyhow::Result<()> {
    let mut hosted = Hosted::open().await?;
    hosted.write("Before").await?;
    let scopes = KeptQuery::new(hosted.graph.query_all::<(ScopeView, TitleView)>()?);
    loaded_with(&scopes, "Before").await?;

    hosted.come_back("While away", Askings::Refused).await?;
    until("Ankurah gives the list up", || scopes.error().peek().is_some()).await;
    hosted.askings_are(Askings::Answered);
    for _ in 0..1_000 {
        Executor::poll_local();
        tokio::task::yield_now().await;
    }
    assert!(SLEPT.with_borrow(Vec::is_empty), "it waits to ask again");
    assert!(scopes.error().peek().is_some() && !scopes.is_behind());
    assert_eq!(given_up().get_untracked(), GivenUp::default());
    assert!(header().contains(">Connected<"), "{}", header());
    assert!(!bar().contains("reload-bar"), "{}", bar());
    Ok(())
}
