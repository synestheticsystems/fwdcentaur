//! The one way the page writes: every operation of `fwd_core` that may write runs through [`write`],
//! the companion view's through [`while_writing`], which goes the same way.
//!
//! On a server's page a commit can succeed in the page's memory alone, when the connection is lost
//! just as it is sent. The page then shows a change the server never had, and only loading it again
//! takes that back. So the page writes nothing more from then on (`fwd_core::project_graph`,
//! `write_gate`), and a bar above it says so ([`may_hold_unsaved`]). The graph refuses such a page's
//! commits by itself. It cannot see an operation that finds its work done already, in the page's own
//! copy, and commits nothing, and that one would be told to the person as saved: which is why an
//! operation is refused here, before it starts.

#[cfg(not(feature = "cloud"))]
mod watch;

use super::graph;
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
    written.await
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
        fwd_core::project_graph::{ProjectGraph, ProjectGraphError},
        leptos::prelude::*,
        std::sync::Arc,
    };

    use std::ops::Range;
    use std::path::{Path, PathBuf};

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
