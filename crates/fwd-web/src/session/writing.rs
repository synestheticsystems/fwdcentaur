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
}
