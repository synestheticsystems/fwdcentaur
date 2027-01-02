//! fwd-core: the Ankurah components and rules shared by the daemon (hosting the durable node that
//! holds every project), the CLI (an ephemeral node) and the web UI (an ephemeral node in the
//! browser). Everything with semantics lives here so clients, the daemon and tests run one
//! implementation, and all of it reads and writes one project at a time, through
//! [`project_graph::ProjectGraph`], but for the two writes that reach a record of another project,
//! which that module names. See docs/design/data-model.md.
//!
//! Features: `native` (default) adds the daemon client, the project directories, git-driven
//! anchoring and the contracts of a search's modules; `wasm` compiles the rest for the browser
//! (crates/fwd-web); `uniffi` gives the components bindings for a Swift app; `test-support` brings the
//! tests that every vector index runs, for the tests of the crate that has one.

#[cfg(feature = "uniffi")]
uniffi::setup_scaffolding!();

pub mod active_hours;
pub mod anchor_name;
#[cfg(feature = "native")]
pub mod anchoring;
pub mod answering;
#[cfg(feature = "native")]
pub mod backup;
mod calendar;
#[cfg(feature = "native")]
pub mod daemon;
pub mod daemon_socket;
pub mod decision_log;
pub mod dormancy;
#[cfg(feature = "native")]
pub mod durable;
pub mod fading;
pub mod file_mention;
pub mod former_ids;
pub mod guidance;
pub mod hold;
pub mod intentions;
pub mod labels;
pub mod last_uses;
mod lifecycle;
pub mod live_read;
pub mod memories;
pub mod messages;
#[cfg(feature = "native")]
mod minted;
pub mod model;
pub mod naming;
pub mod not_before;
pub mod ops;
pub mod position;
#[cfg(feature = "native")]
pub mod project;
pub mod project_graph;
#[cfg(all(test, feature = "native"))]
mod project_work;
pub mod query;
pub mod question_priority;
pub mod reason;
pub mod references;
pub mod route;
pub mod routing;
pub mod rules;
#[cfg(feature = "native")]
pub mod search_contract;
pub mod session_key;
pub mod session_view;
#[cfg(feature = "native")]
pub mod sidecar;
pub mod signed_in;
#[cfg(feature = "native")]
pub mod store_signpost;
pub mod subject;
#[cfg(feature = "native")]
pub mod task_move;
pub mod working_set;

/// Milliseconds since the Unix epoch, wall clock. Informational only: Ankurah's causal ordering
/// decides merges, not these timestamps.
#[cfg(not(target_arch = "wasm32"))]
pub fn now_ms() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// The browser has no `SystemTime`; `Date.now()` is the same clock.
#[cfg(target_arch = "wasm32")]
pub fn now_ms() -> i64 {
    js_sys::Date::now() as i64
}
