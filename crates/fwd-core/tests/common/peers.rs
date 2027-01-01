//! A client's node and the daemon's in one process, joined by what a socket would carry, so that a test
//! hears what the client asks the daemon for, or has something happen on the daemon between two of its
//! requests.

// Not every suite has one thing happen at one moment (`client_with_a_moment`).
#![allow(dead_code)]

use ankurah::core::connector::{PeerSender, SendError};
use ankurah::proto::{NodeMessage, NodeRequestBody};
use ankurah::{EntityId, Node, PermissiveAgent};
use ankurah_storage_sqlite::SqliteStorageEngine;
use anyhow::Result;
use std::future::{ready, Future};
use std::sync::Arc;
use tokio::sync::{mpsc, oneshot};

pub type SqliteNode = Node<SqliteStorageEngine, PermissiveAgent>;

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

/// A way to `node`, which takes each message sent on it once what `first` does with it is over.
fn way_to<F>(node: &SqliteNode, mut first: impl FnMut(&NodeMessage) -> F + Send + 'static) -> Box<Way>
where
    F: Future<Output = ()> + Send + 'static,
{
    let (messages, mut sent) = mpsc::unbounded_channel();
    let taking = node.clone();
    tokio::spawn(async move {
        while let Some(message) = sent.recv().await {
            first(&message).await;
            let node = taking.clone();
            tokio::spawn(async move { node.handle_message(message).await });
        }
    });
    Box::new(Way { to: node.id, messages })
}

/// A client's node over a store of its own, joined to `daemon`, which takes each message of the client's
/// once what `first` does with it is over.
pub async fn client_of<F>(
    daemon: &SqliteNode,
    first: impl FnMut(&NodeMessage) -> F + Send + 'static,
) -> Result<SqliteNode>
where
    F: Future<Output = ()> + Send + 'static,
{
    let client = Node::new(Arc::new(SqliteStorageEngine::open_in_memory().await?), PermissiveAgent::new());
    join(&client, daemon, first).await?;
    client.wait_ready().await?;
    Ok(client)
}

/// Joins `client` to `daemon` as [`client_of`] does, for the first time or after they were parted
/// ([`part`]).
pub async fn join<F>(
    client: &SqliteNode,
    daemon: &SqliteNode,
    first: impl FnMut(&NodeMessage) -> F + Send + 'static,
) -> Result<()>
where
    F: Future<Output = ()> + Send + 'static,
{
    client.register_peer(daemon.presence().await?, way_to(daemon, first)).await?;
    daemon.register_peer(client.presence().await?, way_to(client, |_| ready(()))).await?;
    Ok(())
}

/// Takes the connection between `client` and `daemon` away, as a socket that closed does.
pub fn part(client: &SqliteNode, daemon: &SqliteNode) {
    client.deregister_peer(daemon.id);
    daemon.deregister_peer(client.id);
}

/// A client's node as [`client_of`] gives one, and `meanwhile` done once, before the daemon takes the first
/// request that `before` picks. What came of it can be received once the client has its answer, and nothing
/// where no request was picked.
pub async fn client_with_a_moment(
    daemon: &SqliteNode,
    before: impl Fn(&NodeRequestBody) -> bool + Send + 'static,
    meanwhile: impl Future<Output = Result<()>> + Send + 'static,
) -> Result<(SqliteNode, oneshot::Receiver<Result<()>>)> {
    let (done, outcome) = oneshot::channel();
    let mut moment = Some((meanwhile, done));
    let client = client_of(daemon, move |message| {
        let now = match message {
            NodeMessage::Request { request, .. } if before(&request.body) => moment.take(),
            _ => None,
        };
        async move {
            if let Some((meanwhile, done)) = now {
                let _ = done.send(meanwhile.await);
            }
        }
    })
    .await?;
    Ok((client, outcome))
}
