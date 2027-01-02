//! Why a search ended without an answer, each in one sentence that says what to do.
//!
//! Without one, whoever searches would take it that there is nothing to find. None of them quotes a record or the query.

use super::words_keeper::WordsKeeper;
use crate::BUILD;
use fwd_core::project::Paths;
use fwd_core::search_contract::health::search_health::SearchSaid;
use fwd_core::search_contract::health::words_state::{WhyNotLevel, WordsLevel, WordsState};
use fwd_search::search::lines::why_not_level;
use fwd_search::search::SearchError;
use fwd_search::SearchIndexError;
use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub(crate) enum Ended {
    #[error("the daemon was started again while this search ran; search again")]
    StartedAgain,

    #[error("the daemon stopped while this search ran; search again, which starts it")]
    Stopped,

    #[error(
        "the running daemon, {}, is older than this command, build {BUILD}, and keeps no search index that this command can read. Until `fwd daemon stop` ends it, no search is answered; every session on this machine uses that daemon, so an agent asks its person first",
        named(build)
    )]
    OlderDaemon { build: Option<String> },

    #[error(
        "the running daemon, {}, is of another build than this command, build {BUILD}, and what it says of its search index cannot be read here. Use the `fwd` of that build, or, where this one is the newer, have the person run `fwd daemon stop`",
        named(build)
    )]
    DaemonOfAnotherBuild { build: Option<String> },

    #[error("the daemon could not be asked how its search index stands; search again in a moment")]
    CouldNotBeAsked { source: anyhow::Error },

    #[error("the daemon has no search index open: {}. Its log, {}, says more", why_not_level(*why), log.display())]
    NotOpen { why: WhyNotLevel, log: PathBuf },

    #[error("the search index {} is locked by another process; search again in a moment", file.display())]
    Locked { file: PathBuf },

    #[error("the daemon is still making the search index; search again in a moment")]
    StillMaking,

    #[error(
        "the daemon on port {port} keeps a search index, and {} is not it. Either `FWD_DATA_DIR` and `FWD_RUNTIME_DIR` name folders that do not belong together, or the file was deleted while the daemon ran, and then it is made again when the daemon next starts",
        file.display()
    )]
    AnotherFolder { port: u16, file: PathBuf },

    /// The file is of no use to a search, and would not be a moment later. The crate's sentence names it.
    #[error("{met}. This command goes by the data folder {}", data_folder.display())]
    OfNoUse { met: SearchIndexError, data_folder: PathBuf },
}

/// A daemon's build, as a sentence names it after the daemon.
fn named(build: &Option<String>) -> String {
    match build {
        Some(build) => format!("build {build}"),
        None => "which does not name its build".to_owned(),
    }
}

impl Ended {
    /// Whether the daemon that the command joined is gone. Such a command ends with an exit status of its own.
    pub(crate) fn lost_its_daemon(&self) -> bool {
        match self {
            Ended::StartedAgain | Ended::Stopped => true,
            Ended::OlderDaemon { .. }
            | Ended::DaemonOfAnotherBuild { .. }
            | Ended::CouldNotBeAsked { .. }
            | Ended::NotOpen { .. }
            | Ended::Locked { .. }
            | Ended::StillMaking
            | Ended::AnotherFolder { .. }
            | Ended::OfNoUse { .. } => false,
        }
    }

    /// Why there is no answer though the search index was waited for. `met` is what the last look at the file met, and
    /// `words` how `daemon` says since then that they stand.
    ///
    /// A reason explains what was met only while the daemon has not opened the words, or has given them up. One that
    /// says the words are behind has opened its file and named itself in it, for want of room too, so another file, or
    /// none, is not explained by that.
    pub(super) fn after_a_wait(
        met: &SearchError,
        words: &WordsState,
        daemon: &impl WordsKeeper,
        paths: &Paths,
    ) -> Ended {
        let (are_kept, why) = match words.level {
            WordsLevel::NotOpenYet => (false, words.reason),
            WordsLevel::Failed => (false, Some(words.reason.unwrap_or(WhyNotLevel::Failed))),
            WordsLevel::CatchingUp | WordsLevel::Current | WordsLevel::Behind => (true, None),
        };
        let file = paths.search_words_path();
        // A daemon of this build lays its file out as this build does, so an older file is not the one it keeps.
        let of_another_build = daemon.build() != Some(BUILD);
        match why {
            _ if are_kept && of_another_build && has_an_older_layout(met) => {
                Ended::OlderDaemon { build: daemon.build().map(str::to_owned) }
            }
            Some(why) => Ended::NotOpen { why, log: paths.log_path() },
            None if met.is_a_lock() => Ended::Locked { file },
            None if are_kept => Ended::AnotherFolder { port: daemon.port(), file },
            None => Ended::StillMaking,
        }
    }
}

fn has_an_older_layout(met: &SearchError) -> bool {
    matches!(met, SearchError::SearchIndex(SearchIndexError::OlderLayout { .. }))
}

/// How the words stand by what `daemon` `said` of search. A daemon that says nothing of them, or nothing that this
/// build reads, ends the search: no wait makes one of another build keep a search index for this one.
pub(super) fn words_by(said: SearchSaid, daemon: &impl WordsKeeper) -> Result<WordsState, Ended> {
    let build = || daemon.build().map(str::to_owned);
    match said {
        SearchSaid::Stands(search) => Ok(search.words),
        SearchSaid::NoField => Err(Ended::OlderDaemon { build: build() }),
        SearchSaid::NotUnderstood => Err(Ended::DaemonOfAnotherBuild { build: build() }),
    }
}

#[cfg(test)]
mod tests;
