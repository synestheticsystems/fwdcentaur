//! The daemon that must keep the words of the search index, as a search asks it.

use crate::mcp::KeptSearchIndex;
use crate::BUILD;
use anyhow::Result;
use fwd_core::daemon::{self, Client};
use fwd_core::search_contract::health::search_health::SearchSaid;

/// The daemon whose search index a search reads. It alone says how the words stand: the file says only whose it is.
pub(super) trait WordsKeeper {
    /// The id it made for itself as it started, which it writes into the file that it keeps.
    fn instance_id(&self) -> &str;

    fn port(&self) -> u16;

    /// The build it runs, and none where it does not name one.
    fn build(&self) -> Option<&str>;

    /// What it said of search before the file is looked for: as the command joined it, or as the call came to it.
    fn said_at_first(&self) -> SearchSaid;

    /// What it says now, and none when it no longer answers.
    async fn says_now(&self) -> Result<Option<SearchSaid>>;

    /// Whether another daemon runs in its place by now.
    fn was_started_again(&self) -> Result<bool>;

    /// Whether the command is still joined to it.
    fn is_joined(&self) -> bool;
}

/// The daemon that a command joined.
impl WordsKeeper for Client {
    fn instance_id(&self) -> &str {
        &self.pf.instance_id
    }

    fn port(&self) -> u16 {
        self.pf.port
    }

    fn build(&self) -> Option<&str> {
        self.build.as_deref()
    }

    fn said_at_first(&self) -> SearchSaid {
        self.search.clone()
    }

    async fn says_now(&self) -> Result<Option<SearchSaid>> {
        daemon::search_said(&self.pf).await
    }

    fn was_started_again(&self) -> Result<bool> {
        Ok(self.named_now()?.is_some_and(|now| now.instance_id != self.pf.instance_id))
    }

    fn is_joined(&self) -> bool {
        self.ws.is_connected()
    }
}

/// The daemon that runs the search itself, for an MCP caller. It asks its own service and makes no request of itself.
/// What ends the daemon ends the search with it, so it is never gone, and no other has come in its place.
impl WordsKeeper for KeptSearchIndex {
    fn instance_id(&self) -> &str {
        &self.instance_id
    }

    fn port(&self) -> u16 {
        self.port
    }

    fn build(&self) -> Option<&str> {
        Some(BUILD)
    }

    fn said_at_first(&self) -> SearchSaid {
        SearchSaid::Stands((self.stands)())
    }

    async fn says_now(&self) -> Result<Option<SearchSaid>> {
        Ok(Some(SearchSaid::Stands((self.stands)())))
    }

    fn was_started_again(&self) -> Result<bool> {
        Ok(false)
    }

    fn is_joined(&self) -> bool {
        true
    }
}
