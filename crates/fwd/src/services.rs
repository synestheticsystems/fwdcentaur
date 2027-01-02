//! Services the daemon runs as live-query reactors, one of each for the daemon's node whatever the
//! number of projects it hosts (docs/DECISIONS.md, D177), over every project's records
//! (`fwd_core::project_graph::NodeGraph`), whose changes they hear through the standing queries they
//! share (`standing_queries`). Two run: routing, which tells whoever a change concerns (`routing`), and
//! search, which keeps the search index and the table of vectors (`search`).

mod routing;
mod search;
pub(crate) mod standing_queries;

use anyhow::Result;
use fwd_core::project_graph::NodeGraph;
use routing::{start_routing, Routing};
pub(crate) use search::EarlyLock;
use search::SearchKeeping;
use standing_queries::StandingQueries;
use tracing::warn;

/// Keeps the daemon's services alive, and the standing queries they listen through; drop to stop them.
pub struct Services {
    _routing: Routing,
    search: SearchKeeping,
    _queries: StandingQueries,
}

/// Opens the standing queries over every project's records in the node `node` reads, and starts every
/// service over them. What the daemon has of the lock of search's folder it has from before that, in
/// `early_lock`.
pub(crate) async fn start(node: NodeGraph, early_lock: EarlyLock) -> Result<Services> {
    let queries = StandingQueries::open(&node).await?;
    Services::start(node, queries, early_lock).await
}

impl Services {
    /// Starts every service over `queries`, which are open on the node `node` reads, and says in the
    /// log which of them the daemon runs without. Search only hears until the daemon listens
    /// ([`SearchKeeping::keep`]).
    pub(crate) async fn start(node: NodeGraph, queries: StandingQueries, early_lock: EarlyLock) -> Result<Services> {
        for (records, why) in queries.unready() {
            warn!("the daemon runs without its standing query of {records}: {why}");
        }
        let search = SearchKeeping::listening(node.clone(), &queries, early_lock);
        let routing = start_routing(node, &queries).await?;
        Ok(Services { _routing: routing, search, _queries: queries })
    }

    pub(crate) fn search(&self) -> &SearchKeeping {
        &self.search
    }
}
