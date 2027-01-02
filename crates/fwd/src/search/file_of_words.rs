//! The file of words that a search reads: whether it is the one that the daemon keeps, and the wait until it is.
//!
//! The daemon listens before it opens its search index. So the first search after an install, which starts the daemon
//! itself, comes before there is a file, and one right after the daemon was started again finds the file of the daemon
//! before. Either comes right by itself, so the file is looked at again for a while. A search only reads it: it never
//! makes, lays out or fills one.

use super::ended::{words_by, Ended};
use super::words_keeper::WordsKeeper;
use anyhow::{Context, Result};
use fwd_core::daemon::LOST_AFTER;
use fwd_core::project::Paths;
use fwd_core::search_contract::health::words_state::WordsState;
use fwd_search::search::{KeptWords, SearchError};
use fwd_search::{Keeper, SearchIndex, SearchIndexError};
use std::future::Future;
use std::time::{Duration, Instant};

/// How long a search waits for the file of words. A test that holds what happens when the time is up has less of it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Waits {
    /// From the first look at the file to the last, however often the search begins again.
    pub(super) in_all: Duration,
    /// Between two looks.
    pub(super) between_looks: Duration,
    /// At a lock that another process holds on the file, in a look and in each read of a search.
    pub(super) at_a_lock: Duration,
}

impl Waits {
    /// Five seconds in all. Between a daemon's first answer and its name in the file lies the opening of one database,
    /// which takes a small part of that on a loaded machine too, and also where a full file of an older layout is
    /// emptied first. A daemon that found the folder still held by the one before it tries again after one second, and
    /// then after two, which fits as well. A search that has waited longer waits for what may not pass at all, so
    /// whoever asked is better told what it is.
    pub(super) const OF_A_SEARCH: Waits = Waits {
        in_all: Duration::from_secs(5),
        between_looks: Duration::from_millis(50),
        at_a_lock: fwd_search::A_SEARCH_WAITS_AT_A_LOCK,
    };
}

// A command whose daemon went away ends after that long by itself, and would then say nothing of the search index.
const _: () = assert!(Waits::OF_A_SEARCH.in_all.as_millis() < LOST_AFTER.as_millis());

/// The file of words that `daemon` must keep, in the data folder that the command goes by.
pub(super) struct FileOfWords<'a, K> {
    daemon: &'a K,
    paths: &'a Paths,
    waits: Waits,
    /// How the words stood as the command joined the daemon.
    at_first: WordsState,
}

/// The search index that the daemon keeps, open to be searched, and what a search of it goes by.
pub(super) struct Found {
    pub(super) index: SearchIndex,
    keeper: Keeper,
    words: WordsState,
}

impl Found {
    pub(super) fn kept(&self) -> KeptWords<'_> {
        KeptWords { keeper: &self.keeper, state: &self.words }
    }
}

impl<'a, K: WordsKeeper> FileOfWords<'a, K> {
    /// An error where the daemon keeps no search index that this build can read. The file is not looked at then.
    pub(super) fn kept_by(daemon: &'a K, paths: &'a Paths, waits: Waits) -> Result<Self, Ended> {
        let at_first = words_by(daemon.said_at_first(), daemon)?;
        Ok(FileOfWords { daemon, paths, waits, at_first })
    }

    /// What `search` gives of the file, once it is the one that the daemon keeps. `search` tells an error of the crate
    /// apart from any other, since the file may be taken over or laid out anew after the look at it: then the search
    /// begins again.
    ///
    /// A search that waited goes by what the daemon says when the wait ends, whichever way it ends, and one that did
    /// not by what it said as it was joined. So a search that finds everything in place asks the daemon nothing more.
    ///
    /// It waits on the runtime and not on a thread, so that nothing goes on waiting for a command that has ended.
    pub(super) async fn searched<T, S>(&self, search: impl Fn(Found) -> S) -> Result<T>
    where
        S: Future<Output = Result<Result<T, SearchError>>>,
    {
        let until = Instant::now() + self.waits.in_all;
        let (mut words, mut waited) = (self.at_first, false);
        loop {
            let met = match self.look().await? {
                Ok((index, keeper)) => {
                    if std::mem::take(&mut waited) {
                        words = self.words_now().await?;
                    }
                    match search(Found { index, keeper, words }).await? {
                        Ok(answer) => return Ok(answer),
                        Err(met) => met,
                    }
                }
                Err(met) => met.into(),
            };
            if !met.may_pass() {
                return Err(self.of_no_use(met));
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                let words = self.words_now().await?;
                return Err(Ended::after_a_wait(&met, &words, self.daemon, self.paths).into());
            }
            if !waited {
                tracing::debug!("waiting for the search index: {met}");
            }
            waited = true;
            tokio::time::sleep(left.min(self.waits.between_looks)).await;
        }
    }

    /// Opens the file, where it is the daemon's.
    async fn look(&self) -> Result<Result<(SearchIndex, Keeper), SearchIndexError>> {
        let (file, keeper) = (self.paths.search_words_path(), Keeper { instance_id: self.daemon.instance_id().into() });
        let at_a_lock = self.waits.at_a_lock;
        let open = move || SearchIndex::open_kept_by(&keeper, &file, at_a_lock).map(|index| (index, keeper));
        let looked = tokio::task::spawn_blocking(open).await;
        looked.context("the thread that was to open the search index ended without an answer")
    }

    /// How the words stand now that the file was waited for.
    ///
    /// A daemon that went away while it was asked may have broken its answer off, which is an error like any other. So
    /// whether it is gone is looked at before such an error is told.
    async fn words_now(&self) -> Result<WordsState> {
        let said = self.daemon.says_now().await;
        if said.is_err() {
            // The end of its connection is seen a moment after the answer was broken off.
            tokio::time::sleep(self.waits.between_looks).await;
        }
        if self.daemon.was_started_again()? {
            return Err(Ended::StartedAgain.into());
        }
        match said {
            Ok(Some(said)) => Ok(words_by(said, self.daemon)?),
            Ok(None) => Err(Ended::Stopped.into()),
            Err(_) if !self.daemon.is_joined() => Err(Ended::Stopped.into()),
            Err(source) => Err(Ended::CouldNotBeAsked { source }.into()),
        }
    }

    /// Of an error that does not pass: what is wrong with the file is told with the folder it was looked for in, and
    /// what is wrong with what was asked by itself.
    fn of_no_use(&self, met: SearchError) -> anyhow::Error {
        match met {
            SearchError::SearchIndex(met) => Ended::OfNoUse { met, data_folder: self.paths.data_dir.clone() }.into(),
            of_what_was_asked => of_what_was_asked.into(),
        }
    }
}

#[cfg(test)]
mod tests;
