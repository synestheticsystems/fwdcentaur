//! A daemon as a search asks it, which says what its test has it say, and the folder of its file of words.

use crate::search::file_of_words::Waits;
use crate::search::words_keeper::WordsKeeper;
use anyhow::{Context, Result};
use fwd_core::project::Paths;
use fwd_core::search_contract::health::search_health::{SearchHealth, SearchSaid, TableLevel, TableState};
use fwd_core::search_contract::health::words_state::{WhyNotLevel, WordsLevel, WordsState};
use fwd_search::{Keeper, SearchIndex};
use rusqlite::Connection;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

/// The daemon that a made-up command joined.
pub(in crate::search) const JOINED: &str = "daemon-a";

/// Of a search whose time is up soon.
pub(in crate::search) const SHORT: Waits = Waits {
    in_all: Duration::from_millis(300),
    between_looks: Duration::from_millis(5),
    at_a_lock: Duration::from_millis(5),
};

/// Of a search that is answered before its time is up.
pub(in crate::search) const LONG: Waits = Waits { in_all: Duration::from_secs(60), ..SHORT };

type Says = Box<dyn Fn() -> Result<Option<SearchSaid>> + Send + Sync>;

pub(in crate::search) struct MadeUpDaemon {
    said_at_first: SearchSaid,
    says_now: Says,
    asked: AtomicUsize,
    pub(in crate::search) build: Option<&'static str>,
    pub(in crate::search) was_started_again: bool,
    pub(in crate::search) is_joined: bool,
}

impl MadeUpDaemon {
    /// One that said `said_at_first`, and says `says_now` whenever it is asked again.
    pub(in crate::search) fn says(
        said_at_first: SearchSaid,
        says_now: impl Fn() -> Result<Option<SearchSaid>> + Send + Sync + 'static,
    ) -> MadeUpDaemon {
        MadeUpDaemon {
            said_at_first,
            says_now: Box::new(says_now),
            asked: AtomicUsize::new(0),
            build: Some("0.0.1-7"),
            was_started_again: false,
            is_joined: true,
        }
    }

    /// One that says `words` whenever it is asked.
    pub(in crate::search) fn whose_words_are(words: WordsState) -> MadeUpDaemon {
        MadeUpDaemon::says(said(words), move || Ok(Some(said(words))))
    }

    /// How often it was asked again.
    pub(in crate::search) fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }
}

impl WordsKeeper for MadeUpDaemon {
    fn instance_id(&self) -> &str {
        JOINED
    }

    fn port(&self) -> u16 {
        7_070
    }

    fn build(&self) -> Option<&str> {
        self.build
    }

    fn said_at_first(&self) -> SearchSaid {
        self.said_at_first.clone()
    }

    async fn says_now(&self) -> Result<Option<SearchSaid>> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        (self.says_now)()
    }

    fn was_started_again(&self) -> Result<bool> {
        Ok(self.was_started_again)
    }

    fn is_joined(&self) -> bool {
        self.is_joined
    }
}

/// What a daemon says whose words are `words`.
pub(in crate::search) fn said(words: WordsState) -> SearchSaid {
    let vectors = TableState { level: TableLevel::Open, reason: None };
    SearchSaid::Stands(SearchHealth { words, vectors, embedder: None, vector_index: None })
}

/// Words that were last level with the store on 2000-02-29 at noon.
pub(in crate::search) fn words(level: WordsLevel, reason: Option<WhyNotLevel>) -> WordsState {
    WordsState { level, reason, last_level_ms: Some(951_825_600_000), unreadable: 0 }
}

/// The folders that a command goes by, which go when the test ends.
pub(in crate::search) struct Folders {
    pub(in crate::search) paths: Paths,
    _folder: tempfile::TempDir,
}

impl Folders {
    pub(in crate::search) fn new() -> Result<Folders> {
        let folder = tempfile::tempdir()?;
        let paths = Paths { runtime_dir: folder.path().join("run"), data_dir: folder.path().join("data") };
        std::fs::create_dir_all(paths.search_dir())?;
        Ok(Folders { paths, _folder: folder })
    }

    pub(in crate::search) fn file(&self) -> PathBuf {
        self.paths.search_words_path()
    }

    /// Makes the file of words where there is none, and has `daemon` keep it.
    pub(in crate::search) fn are_kept_by(&self, daemon: &str) -> Result<()> {
        keeps(daemon, self.file())
    }

    /// The file of words, for a test that writes it as another process.
    pub(in crate::search) fn by_hand(&self) -> Result<Connection> {
        Ok(Connection::open(self.file())?)
    }
}

/// Has `daemon` keep `file`, which this makes where there is none.
pub(in crate::search) fn keeps(daemon: &str, file: PathBuf) -> Result<()> {
    let mut index = SearchIndex::open(&file).context("the file of words is opened to be filled")?;
    Ok(index.name_keeper(&Keeper { instance_id: daemon.to_owned() })?)
}
