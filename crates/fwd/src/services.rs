//! Services the daemon runs as live-query reactors, one of each for the daemon's node whatever the
//! number of projects it hosts (docs/DECISIONS.md, D177), over every project's records
//! (`fwd_core::project_graph::NodeGraph`), whose changes they hear through the standing queries they
//! share (`standing_queries`). One runs: routing, which tells whoever a change concerns (`routing`).

mod routing;
mod standing_queries;

use anyhow::Result;
use fwd_core::project_graph::NodeGraph;
use routing::{start_routing, Routing};
use standing_queries::StandingQueries;

/// Keeps the daemon's services alive, and the standing queries they listen through; drop to stop them.
pub struct Services {
    _routing: Routing,
    _queries: StandingQueries,
}

/// Opens the standing queries over every project's records in the node `node` reads, and starts every
/// service over them.
pub(crate) async fn start(node: NodeGraph) -> Result<Services> {
    let queries = StandingQueries::open(&node).await?;
    let routing = start_routing(node, &queries).await?;
    Ok(Services { _routing: routing, _queries: queries })
}
