//! The one way the page writes: every operation of `fwd_core` that may write runs through [`write`],
//! those of the companion view, and of the app's views that its panel draws, through [`while_writing`],
//! which goes the same way.
//!
//! On a server's page a commit can succeed in the page's memory alone, when the connection is lost
//! just as it is sent. The page then shows a change the server never had, and only loading it again
//! takes that back. So the page writes nothing more from then on (`fwd_core::project_graph`,
//! `write_gate`), and a bar above it says so ([`may_hold_unsaved`]). The graph refuses such a page's
//! commits by itself. It cannot see an operation that finds its work done already, in the page's own
//! copy, and commits nothing, and that one would be told to the person as saved: which is why an
//! operation is refused here, before it starts.

#[cfg(test)]
mod page_writes;
#[cfg(not(feature = "cloud"))]
mod watch;

#[cfg(test)]
pub(crate) use page_writes::PageWrites;

use super::graph;
use fwd_core::project_graph::ProjectGraphError;
use leptos::prelude::*;
use std::future::Future;
use std::sync::OnceLock;

static MAY_HOLD_UNSAVED: OnceLock<ArcRwSignal<bool>> = OnceLock::new();

/// Whether the page may show a change that the server does not have, after which it writes nothing
/// more until it is loaded again. Only a server's page ever turns it true (`held_to_connection`).
pub fn may_hold_unsaved() -> ArcRwSignal<bool> {
    MAY_HOLD_UNSAVED.get_or_init(|| ArcRwSignal::new(false)).clone()
}

/// Runs `operation`, one of `fwd_core`'s that may write, unless the page's writes have stopped: it
/// then fails before it begins, saying that the page has to be loaded again.
pub async fn write<T>(operation: impl Future<Output = anyhow::Result<T>>) -> anyhow::Result<T> {
    graph().write(operation).await
}

/// Runs `operation` as [`write`] does, for a view that says of each write whether the host has it. The
/// graph of a server's page answers that itself, its writes being held to the connection; on the
/// daemon's page the connection is watched meanwhile (`watch`).
pub async fn while_writing<T>(operation: impl Future<Output = anyhow::Result<T>>) -> anyhow::Result<T> {
    let written = write(operation);
    #[cfg(not(feature = "cloud"))]
    let written = watch::watched(written);
    counted(&writes_under_way(), written).await
}

/// Runs `work`, which reads what its write needs and then makes that through [`while_writing`], as a write under
/// way from its start: its text is on its way as the read begins. The connection is watched while the write
/// runs, and not before, so that one lost during the read leaves nothing unconfirmed.
pub async fn counted_as_writing<T>(work: impl Future<Output = anyhow::Result<T>>) -> anyhow::Result<T> {
    counted(&writes_under_way(), work).await
}

/// Whether `why`, the error a write of the page's ended with, leaves it unconfirmed: the connection was
/// lost while it was sent, so that the host may have what it wrote or not. Any other error says that
/// nothing was written: the operation was refused, the connection was lost before it began, or the page's
/// writes have stopped.
pub fn left_unconfirmed(why: &anyhow::Error) -> bool {
    #[cfg(not(feature = "cloud"))]
    if why.downcast_ref() == Some(&watch::Lost::Unconfirmed) {
        return true;
    }
    matches!(why.downcast_ref(), Some(ProjectGraphError::MayNotHaveReached(_)))
}

static UNDER_WAY: OnceLock<ArcRwSignal<usize>> = OnceLock::new();

/// How many writes are under way that were made through [`while_writing`], one that runs in
/// [`counted_as_writing`] counted for each.
pub fn writes_under_way() -> ArcRwSignal<usize> {
    UNDER_WAY.get_or_init(|| ArcRwSignal::new(0)).clone()
}

/// Whether a write that [`writes_under_way`] counts is under way, wherever on the page it was made: what it
/// was made from must stay, to take back a text whose write fails.
pub fn write_under_way() -> bool {
    writes_under_way().get_untracked() > 0
}

/// Runs `work` counted in `under_way`, until it ends or is dropped.
async fn counted<T>(under_way: &ArcRwSignal<usize>, work: impl Future<Output = T>) -> T {
    struct Counted<'a>(&'a ArcRwSignal<usize>);
    impl Drop for Counted<'_> {
        fn drop(&mut self) {
            self.0.update(|count| *count -= 1);
        }
    }
    under_way.update(|count| *count += 1);
    let _counted = Counted(under_way);
    work.await
}

#[cfg(test)]
mod tests {
    #[cfg(feature = "cloud")]
    use {
        super::{may_hold_unsaved, while_writing, write},
        crate::app::ReloadBar,
        crate::kept_query::{given_up, GivenUp},
        crate::session::{connections::Connections, graph, held_to_connection, CONNECTIONS, GRAPH},
        ankurah::policy::DEFAULT_CONTEXT,
        ankurah::signals::{Mut, Subscribe},
        ankurah::{Node, PermissiveAgent},
        ankurah_storage_sqlite::SqliteStorageEngine,
        fwd_core::model::{PrincipalKind, RelationView},
        fwd_core::ops,
        fwd_core::project_graph::ProjectGraph,
        std::sync::Arc,
    };
    #[cfg(not(feature = "cloud"))]
    use {
        super::{write_under_way, writes_under_way},
        crate::kept_query::tests::{Askings, Hosted},
        crate::message_row::send_followed_reply,
        crate::session::{held_to_connection, GRAPH},
        ankurah::EntityId,
    };

    use super::{counted, left_unconfirmed, PageWrites};
    use ankurah::error::MutationError;
    use anyhow::anyhow;
    use futures::channel::oneshot;
    use futures::executor::block_on;
    use futures::FutureExt;
    use fwd_core::project_graph::ProjectGraphError;
    use leptos::prelude::*;
    use std::ops::Range;
    use std::path::{Path, PathBuf};

    /// Two writes under way, one of which is dropped before it ends, as one is with the page it was made
    /// on: each is counted from its start until it is over, either way.
    #[test]
    fn a_write_is_under_way_from_its_start_until_it_ends_or_is_dropped() {
        let under_way = ArcRwSignal::new(0);
        let count = || under_way.get_untracked();
        let (release, released) = oneshot::channel::<()>();
        let mut ends = Box::pin(counted(&under_way, released));
        let mut dropped = Box::pin(counted(&under_way, std::future::pending::<()>()));
        assert_eq!(count(), 0, "neither has begun");
        assert!(ends.as_mut().now_or_never().is_none() && dropped.as_mut().now_or_never().is_none());
        assert_eq!(count(), 2);
        drop(dropped);
        assert_eq!(count(), 1);
        release.send(()).unwrap();
        block_on(ends).unwrap();
        assert_eq!(count(), 0);
    }

    /// The person answers a message that the page asks the daemon for first, and the connection drops while it
    /// does: the answer is a write under way from the moment it was sent, and its end is that of a read that
    /// failed, which sent nothing and leaves nothing unconfirmed.
    #[cfg(not(feature = "cloud"))]
    #[tokio::test]
    async fn an_answer_is_under_way_while_its_message_is_asked_for_and_a_connection_lost_then_leaves_it_unsent(
    ) -> anyhow::Result<()> {
        let _writes = PageWrites::hold();
        let mut hosted = Hosted::open().await?;
        assert!(GRAPH.set(held_to_connection(hosted.graph.clone())).is_ok(), "the page has a graph already");
        let message = EntityId::from_bytes([1; 32]);
        let mut sending = send_followed_reply(hosted.person, message, "The bottom one.".into());
        assert!(!write_under_way(), "it has not begun");
        assert!(sending.as_mut().now_or_never().is_none(), "the daemon answered at once");
        assert_eq!(writes_under_way().get_untracked(), 1);
        hosted.come_back("While away", Askings::Answered).await?;
        let why = sending.await.expect_err("the message was read");
        assert_eq!(why.to_string(), "the message this answers could not be read, so nothing was sent");
        assert!(!left_unconfirmed(&why), "{why:#}");
        assert!(!write_under_way(), "it has ended");
        Ok(())
    }

    /// Every way a write ends without being made, whichever host the page has: one that the connection's
    /// loss left unconfirmed is told by what ended it, whatever is said around it, from one that wrote
    /// nothing, also where the words of both are the same.
    #[test]
    fn a_write_is_left_unconfirmed_only_by_a_connection_lost_while_it_was_sent() {
        let refused = || anyhow!("the intention is withdrawn already");
        let of_the_graph = |why: ProjectGraphError| anyhow::Error::from(why).context("the comment");
        let unanswered = MutationError::General("the answer was lost".into());
        let mut ends = vec![
            (of_the_graph(ProjectGraphError::MayNotHaveReached(None)), true),
            (of_the_graph(ProjectGraphError::MayNotHaveReached(Some(Box::new(unanswered)))), true),
            (of_the_graph(ProjectGraphError::NotConnected), false),
            (of_the_graph(ProjectGraphError::WritesStopped), false),
            (anyhow!(ProjectGraphError::MayNotHaveReached(None).to_string()), false),
            (refused(), false),
        ];
        #[cfg(not(feature = "cloud"))]
        ends.extend([
            (super::watch::Lost::Unconfirmed.into(), true),
            (refused().context(super::watch::Lost::Unconfirmed), true),
            (super::watch::Lost::BeforeWriting.into(), false),
        ]);
        for (why, unconfirmed) in ends {
            assert_eq!(left_unconfirmed(&why), unconfirmed, "{why:#}");
        }
    }

    /// The modules of `fwd_core` whose operations the page writes by: an operation takes the graph
    /// first, and what else the page calls of these modules takes none.
    const WRITERS: [&str; 4] = ["ops::", "intentions::", "dormancy::", "signed_in::"];

    fn sources(folder: &Path, found: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(folder).expect("the folder is read") {
            let path = entry.expect("its entry is read").path();
            if path.is_dir() {
                sources(&path, found);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                found.push(path);
            }
        }
    }

    /// The operations that `source` calls on a graph, each with whether it runs inside a call of `write`
    /// or `while_writing`.
    fn operations(source: &str) -> Vec<(String, bool)> {
        let code: String = source
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .flat_map(str::split_whitespace)
            .collect();
        let held: Vec<Range<usize>> = ["write(", "while_writing("]
            .iter()
            .flat_map(|call| code.match_indices(call).map(|(at, call)| at + call.len()))
            .map(|start| start..start + arguments(&code[start..]))
            .collect();
        let mut found = Vec::new();
        for writer in WRITERS {
            for (at, _) in code.match_indices(writer) {
                let call = &code[at + writer.len()..];
                let name: String = call.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
                let on_a_graph = ["(&graph", "(graph", "(&there", "(there"].iter().any(|graph| {
                    call[name.len()..].strip_prefix(graph).is_some_and(|rest| rest.starts_with([',', ')', '(']))
                });
                if on_a_graph {
                    found.push((name, held.iter().any(|held| held.contains(&at))));
                }
            }
        }
        found
    }

    /// How long a call's arguments are, from after its parenthesis to the one that closes it.
    fn arguments(code: &str) -> usize {
        let mut open = 1;
        code.find(|c| {
            open += match c {
                '(' => 1,
                ')' => -1,
                _ => 0,
            };
            open == 0
        })
        .expect("the call is closed")
    }

    /// Every operation the page runs on a graph goes through `write`, so that the stop stands in front
    /// of it. An operation that only reads, and so may run without it, would be named here.
    #[test]
    fn every_operation_of_the_page_runs_through_write() {
        let mut files = Vec::new();
        sources(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
        let (mut through, mut beside) = (0, Vec::new());
        for file in files {
            let source = std::fs::read_to_string(&file).expect("the source is read");
            let page = source.split("#[cfg(test)]\nmod tests {").next().expect("what stands before its tests");
            for (name, written) in operations(page) {
                if written {
                    through += 1;
                } else {
                    beside.push(format!("{} in {}", name, file.display()));
                }
            }
        }
        assert!(beside.is_empty(), "run beside `write`: {beside:#?}");
        assert!(through > 20, "only {through} operations were found");
    }

    /// The reading above tells an operation that goes through `write` from one that does not, however
    /// the call is broken over lines.
    #[test]
    fn an_operation_beside_write_is_told_from_one_that_goes_through_it() {
        let through =
            "session::write(ops::claim(\n    &graph(), me)).await; while_writing(intentions::reword(&there, by))";
        assert_eq!(operations(through), [("claim".to_string(), true), ("reword".to_string(), true)]);
        let beside = "ops::claim(&graph, me).await; ops::text(said); fwd_core::dormancy::wrote(&there, by)";
        assert_eq!(operations(beside), [("claim".to_string(), false), ("wrote".to_string(), false)]);
    }

    /// The graph's own answer to a write that did not go through.
    #[cfg(feature = "cloud")]
    #[track_caller]
    fn answer(refused: anyhow::Result<()>) -> ProjectGraphError {
        refused.expect_err("the write is answered as done").downcast().expect("the graph's own answer")
    }

    /// A server's page puts a task in a scope, and its connection is lost and back before the commit is
    /// over: the page then holds the change, and no one has confirmed it. The bar stands from then on, and
    /// whatever the page starts next is refused, also the same change again, which by itself would find
    /// the task in the scope already, commit nothing and answer that it is done.
    ///
    /// It is the page's own way from the gate to the bar: its graph, held to the connections the page
    /// counts, and the signal the bar is drawn by. Each of these a page has once, so this is the one test
    /// that sets them, and the one that can see the bar say what else it is drawn by, the page's count of
    /// its live queries given up.
    #[cfg(feature = "cloud")]
    #[tokio::test]
    async fn a_change_that_may_be_unsaved_raises_the_bar_and_stops_every_write_of_the_page() -> anyhow::Result<()> {
        let _writes = PageWrites::hold();
        let storage = SqliteStorageEngine::open_in_memory().await?;
        let node = Node::new_durable(Arc::new(storage), PermissiveAgent::new());
        node.wait_ready().await?;
        let held =
            ProjectGraph::ensure(node.context_async(DEFAULT_CONTEXT).await?, uuid::Uuid::new_v4(), "alpha").await?;
        let by = ops::ensure_principal(&held, "person", "Person", PrincipalKind::Human, None).await?;
        let scope = ops::CreateScope { title: "Docs".into(), ..Default::default() };
        let scope = ops::create_scope(&held, by, scope).await?;
        let task =
            ops::create_task(&held, by, ops::CreateTask { title: "Move me".into(), ..Default::default() }).await?;

        let connected = Mut::new(true);
        assert!(
            CONNECTIONS.set(Connections::of(&connected.read())).is_ok(),
            "the page's connections are counted already"
        );
        assert!(GRAPH.set(held_to_connection(held.clone())).is_ok(), "the page has a graph already");
        let bar = || Owner::new().with(|| view! { <ReloadBar/> }.to_html());
        let change = async || ops::change_scopes(&graph(), by, task, &[scope], &[]).await;
        write(async { Ok(()) }).await?;
        assert!(!bar().contains("reload-bar"), "the bar stands before anything happened");
        given_up().set(GivenUp::of(1, 1));
        assert!(bar().contains("some of it could not be loaded"), "{}", bar());
        given_up().set(GivenUp::default());

        // The page's queries hear of the change as its commit ends, and the connection goes then.
        let relations = held.query_all::<RelationView>()?;
        relations.wait_initialized().await?;
        let lost = relations.subscribe(move |_| {
            connected.set(false);
            connected.set(true);
        });
        assert!(matches!(answer(write(change()).await), ProjectGraphError::MayNotHaveReached(None)));
        drop(lost);

        assert!(may_hold_unsaved().get_untracked(), "the page does not know that it may hold an unsaved change");
        assert!(bar().contains("this page may show a change that was not saved"), "{}", bar());
        change().await.expect("by itself the same change finds itself made, and commits nothing");
        assert!(matches!(answer(write(change()).await), ProjectGraphError::WritesStopped));
        assert!(matches!(answer(while_writing(change()).await), ProjectGraphError::WritesStopped));
        let other = ops::CreateScope { title: "Hosting".into(), ..Default::default() };
        let made = write(ops::create_scope(&graph(), by, other)).await;
        assert!(matches!(answer(made.map(drop)), ProjectGraphError::WritesStopped));
        Ok(())
    }
}
