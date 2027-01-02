use super::*;
use crate::search::made_up::daemon::{words, MadeUpDaemon, JOINED};
use fwd_search::Keeper;
use rusqlite::ffi;

fn paths() -> Paths {
    Paths { runtime_dir: "/quay/run".into(), data_dir: "/quay/data".into() }
}

fn missing() -> SearchIndexError {
    SearchIndexError::Missing { path: paths().search_words_path() }
}

fn of_an_older_layout() -> SearchIndexError {
    SearchIndexError::OlderLayout { path: paths().search_words_path(), found: 0, built: 1 }
}

fn a_lock() -> SearchIndexError {
    let source = rusqlite::Error::SqliteFailure(ffi::Error::new(ffi::SQLITE_BUSY), None);
    SearchIndexError::Sqlite { path: paths().search_words_path(), source }
}

/// What is said where the last look met `met`, and the daemon says that the words are at `level` for `reason`.
fn after_a_wait(met: SearchIndexError, level: WordsLevel, reason: Option<WhyNotLevel>) -> String {
    let words = words(level, reason);
    after_a_wait_for(&MadeUpDaemon::whose_words_are(words), met, words)
}

fn after_a_wait_for(daemon: &MadeUpDaemon, met: SearchIndexError, words: WordsState) -> String {
    Ended::after_a_wait(&met.into(), &words, daemon, &paths()).to_string()
}

const STILL_MAKING: &str = "the daemon is still making the search index; search again in a moment";
const LOCKED: &str =
    "the search index /quay/data/search/words.sqlite is locked by another process; search again in a moment";
const ANOTHER_FOLDER: &str = "the daemon on port 7070 keeps a search index, and /quay/data/search/words.sqlite is not it. Either `FWD_DATA_DIR` and `FWD_RUNTIME_DIR` name folders that do not belong together, or the file was deleted while the daemon ran, and then it is made again when the daemon next starts";

#[test]
fn words_that_are_not_open_or_have_failed_end_a_search_with_the_daemons_reason_where_it_has_one() {
    use WhyNotLevel::*;
    for (why, in_words) in [
        (FolderHeld, "another process holds the folder it is kept in"),
        (NoRoom, "there is too little room on the disk to write it"),
        (LiveQueryNotOpen, "the daemon does not hear of every change yet"),
        (
            ViewInDoubt,
            "the daemon cannot be sure that it sees every record, and brings the index level when it is next started",
        ),
        (Failed, "reading or writing it failed"),
    ] {
        let said =
            format!("the daemon has no search index open: {in_words}. Its log, /quay/data/daemon.log, says more");
        for level in [WordsLevel::NotOpenYet, WordsLevel::Failed] {
            // Whatever was met, a lock too: the daemon says what keeps the search index from being there.
            for met in [missing(), a_lock(), of_an_older_layout()] {
                assert_eq!(after_a_wait(met, level, Some(why)), said, "{level:?}");
            }
        }
    }
    let failed = after_a_wait(missing(), WordsLevel::Failed, None);
    assert_eq!(failed, after_a_wait(missing(), WordsLevel::Failed, Some(Failed)), "no reason is told as a failure");
}

#[test]
fn words_that_are_not_open_for_no_reason_are_still_being_made_unless_a_lock_was_met() {
    assert_eq!(after_a_wait(missing(), WordsLevel::NotOpenYet, None), STILL_MAKING);
    assert_eq!(after_a_wait(of_an_older_layout(), WordsLevel::NotOpenYet, None), STILL_MAKING);
    assert_eq!(after_a_wait(a_lock(), WordsLevel::NotOpenYet, None), LOCKED);
}

/// A daemon that says so has named itself in its file, also one without room on its disk. So a file that is not there
/// is not explained by its reason.
#[test]
fn words_that_are_kept_are_in_another_folder_than_the_one_looked_in_whatever_reason_they_are_behind_for() {
    use WhyNotLevel::*;
    let kept_by_another = || SearchIndexError::KeptByAnother {
        path: paths().search_words_path(),
        keeper: Keeper { instance_id: "daemon-b".into() },
    };
    let behind = [NoRoom, LiveQueryNotOpen, ViewInDoubt, Failed].map(|why| (WordsLevel::Behind, Some(why)));
    for (level, why) in [(WordsLevel::CatchingUp, None), (WordsLevel::Current, None)].into_iter().chain(behind) {
        for met in [missing(), kept_by_another()] {
            assert_eq!(after_a_wait(met, level, why), ANOTHER_FOLDER, "{level:?}, {why:?}");
        }
        assert_eq!(after_a_wait(a_lock(), level, why), LOCKED, "{level:?}, {why:?}");
        let older = after_a_wait(of_an_older_layout(), level, why);
        assert!(older.starts_with("the running daemon, build 0.0.1-7, is older than this command"), "{older}");

        let words = words(level, why);
        let mut of_this_build = MadeUpDaemon::whose_words_are(words);
        of_this_build.build = Some(BUILD);
        let another = after_a_wait_for(&of_this_build, of_an_older_layout(), words);
        assert_eq!(another, ANOTHER_FOLDER, "{level:?}, {why:?}: such a daemon keeps no file of an older layout");
    }
}

#[test]
fn a_daemon_of_another_build_is_named_with_what_to_do_about_it() {
    let words = words(WordsLevel::Current, None);
    for (build, named) in [(Some("0.0.1-7"), "build 0.0.1-7"), (None, "which does not name its build")] {
        let mut daemon = MadeUpDaemon::whose_words_are(words);
        daemon.build = build;
        let says = |said| words_by(said, &daemon).err().map(|ended| ended.to_string());
        let older = format!("the running daemon, {named}, is older than this command, build {BUILD}, and keeps no search index that this command can read. Until `fwd daemon stop` ends it, no search is answered; every session on this machine uses that daemon, so an agent asks its person first");
        assert_eq!(says(SearchSaid::NoField), Some(older));
        let another = format!("the running daemon, {named}, is of another build than this command, build {BUILD}, and what it says of its search index cannot be read here. Use the `fwd` of that build, or, where this one is the newer, have the person run `fwd daemon stop`");
        assert_eq!(says(SearchSaid::NotUnderstood), Some(another));
        assert_eq!(says(daemon.said_at_first()), None, "{JOINED} says how its words stand");
    }
}

#[test]
fn a_daemon_that_went_away_is_said_to_have_and_nothing_else_is_an_end_of_that_kind() {
    assert_eq!(Ended::StartedAgain.to_string(), "the daemon was started again while this search ran; search again");
    assert_eq!(Ended::Stopped.to_string(), "the daemon stopped while this search ran; search again, which starts it");
    assert!(Ended::StartedAgain.lost_its_daemon() && Ended::Stopped.lost_its_daemon());
    assert!(!Ended::StillMaking.lost_its_daemon());
}
