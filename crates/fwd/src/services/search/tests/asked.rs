//! A search that the daemon runs itself, as a tool of its MCP endpoint, over the search index as the service keeps it.

use super::*;
use crate::mcp::caller::{Caller, Thread};
use crate::mcp::{Endpoint, Hosting, KeptSearchIndex, NoWake, Operations};
use crate::on_a_worker;
use anyhow::Context;
use fwd_core::project::NamedProject;
use serde_json::json;
use uuid::Uuid;

/// The daemon's MCP endpoint over the harbour's store, which hosts alpha alone.
struct Host {
    paths: Paths,
    alpha: ProjectGraph,
    search: Arc<SearchKeeping>,
}

impl Hosting for Host {
    fn paths(&self) -> &Paths {
        &self.paths
    }

    fn page(&self) -> String {
        String::new()
    }

    fn projects(&self) -> Vec<(Uuid, String, Option<String>)> {
        vec![(Uuid::nil(), "alpha".into(), None)]
    }

    fn open(&self, id: Uuid) -> Option<(NamedProject, ProjectGraph)> {
        Some((NamedProject { id, name: "alpha".into() }, self.alpha.clone()))
    }

    fn search_index(&self) -> Option<KeptSearchIndex> {
        let search = Arc::clone(&self.search);
        let stands = Arc::new(move || search.stands());
        Some(KeptSearchIndex { instance_id: "daemon-a".into(), port: 7_070, stands })
    }
}

/// A new folder on a disk that is full: the daemon makes a file that names it and holds nothing, so that whoever
/// searches is told why there is nothing in it.
#[test]
fn on_a_full_disk_a_search_is_answered_and_says_why_the_index_is_behind() -> Result<()> {
    on_a_worker(async {
        let (harbour, disk) = (Harbour::new().await?, Disk::default());
        harbour.task("Count the lanterns").await?;
        disk.is_full(true);
        let search = Arc::new(harbour.search());
        harbour.keeps_on(disk.free(), bounds(), &search, harbour.reads_as_the_daemon());
        stand(&search, (WordsLevel::Behind, Some(WhyNotLevel::NoRoom))).await;

        let host = Host { paths: harbour.paths(), alpha: harbour.alpha.clone(), search: Arc::clone(&search) };
        let (thread, session) = ("t-quay".to_owned(), "t-quay".to_owned());
        let whoever = Caller::Thread(Thread { subject: "codex:t-quay/t-quay".into(), thread, session, parent: None });
        let asks = json!({"project": "alpha", "query": "lanterns"});
        let asks = asks.as_object().context("no arguments")?;
        let endpoint = Operations::new(Endpoint::Daemon, Arc::new(NoWake));
        let lines = async || endpoint.call(&host, &whoever, "search", asks).await.result.map_err(anyhow::Error::msg);
        let told = lines().await?["lines"].clone();
        let first = told[0].as_str().context("no first line")?;
        let why = "; the search index is behind the store, since there is too little room on the disk to write it, and has not been level with it since the daemon started";
        assert!(first.starts_with("0 of 0 in alpha") && first.contains(why), "{told}");
        let last = told[1].as_str().context("no last line")?;
        assert!(last.ends_with("do not take it that there is nothing; search again later"), "{told}");

        disk.is_full(false);
        stand(&search, CURRENT).await;
        let told = lines().await?["lines"].clone();
        assert!(told[1].as_str().is_some_and(|line| line.contains("Count the lanterns")), "{told}");
        Ok(())
    })
}
