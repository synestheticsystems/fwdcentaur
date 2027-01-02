//! Services the daemon runs as live-query reactors, one of each for the daemon's node whatever the
//! number of projects it hosts (docs/DECISIONS.md, D177), over every project's records
//! (`fwd_core::project_graph::NodeGraph`). One runs: routing, which tells whoever a change concerns
//! (`routing`).

mod routing;

pub use routing::{start, Routing};
