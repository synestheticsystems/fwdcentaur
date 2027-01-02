use super::*;
use crate::search::made_up::daemon::{keeps, said, words, Folders, MadeUpDaemon, JOINED, LONG, SHORT};
use anyhow::{anyhow, bail};
use fwd_core::search_contract::health::search_health::SearchSaid;
use fwd_core::search_contract::health::words_state::WordsLevel;
use fwd_core::search_contract::likeness::LikenessOff;
use fwd_search::search::searcher::Searcher;
use fwd_search::search::SearchOptions;
use rusqlite::Connection;
use std::fs::Permissions;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock};
use tokio::sync::Notify;

/// A search of the file that was found, for a word that no record holds.
fn search(found: &Found) -> Result<WordsState, SearchError> {
    let searcher = Searcher { project: "project-a", scopes: &[], session: None };
    let options = SearchOptions::default();
    let likeness = |_: &_| Err(LikenessOff::NoEmbedder);
    Ok(found.index.search("lanterns", &[], &found.kept(), &searcher, &options, likeness)?.words_state)
}

/// How the words stand by which a search of `daemon`'s file goes.
async fn searched(daemon: &MadeUpDaemon, folders: &Folders, waits: Waits) -> Result<WordsState> {
    let file = FileOfWords::kept_by(daemon, &folders.paths, waits)?;
    file.searched(|found| async move { Ok(search(&found)) }).await
}

/// Why a search of `daemon`'s file ended without an answer.
async fn ended(daemon: &MadeUpDaemon, folders: &Folders, waits: Waits) -> Result<Ended> {
    match searched(daemon, folders, waits).await {
        Ok(words) => bail!("it was answered: {words:?}"),
        Err(error) => error.downcast(),
    }
}

/// What `searching` gives, where `then` is done once it waits for the file.
async fn once_it_waits<T>(searching: impl Future<Output = Result<T>>, then: impl FnOnce() -> Result<()>) -> Result<T> {
    let waits = Arc::new(Notify::new());
    let tells = Tells(Arc::clone(&waits));
    let log = tracing_subscriber::fmt().with_max_level(tracing::Level::DEBUG).with_writer(move || tells.clone());
    LazyLock::force(&ANOTHER_THAT_HEARS);
    let _heard = tracing::subscriber::set_default(log.finish());
    tokio::pin!(searching);
    tokio::select! {
        biased;
        ended = &mut searching => bail!("it ended without waiting: {}", ended.map_or_else(|e| e.to_string(), |_| "answered".into())),
        () = waits.notified() => then()?,
    }
    searching.await
}

/// Whether anybody hears a line of the log is settled as the line is first used. While there is one subscriber, tracing
/// asks for that of the thread that uses it, and that can be another test's, which has none. Where there are two it asks
/// them both.
static ANOTHER_THAT_HEARS: LazyLock<tracing::Dispatch> = LazyLock::new(|| {
    let log = tracing_subscriber::fmt().with_max_level(tracing::Level::DEBUG).with_writer(std::io::sink);
    tracing::Dispatch::new(log.finish())
});

/// Tells of each line of the log that says that a search waits.
#[derive(Clone)]
struct Tells(Arc<Notify>);

impl Write for Tells {
    fn write(&mut self, line: &[u8]) -> std::io::Result<usize> {
        if String::from_utf8_lossy(line).contains("waiting for the search index") {
            self.0.notify_one();
        }
        Ok(line.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// How a file of words stands that is not yet, or no longer, its daemon's to be searched, though it may be so soon.
#[derive(Debug, Clone, Copy)]
enum NotYet {
    Missing,
    Empty,
    WithNoKeeper,
    KeptByAnother,
    OfAnOlderLayout,
    Locked,
}

impl NotYet {
    const ALL: [NotYet; 6] = [
        NotYet::Missing,
        NotYet::Empty,
        NotYet::WithNoKeeper,
        NotYet::KeptByAnother,
        NotYet::OfAnOlderLayout,
        NotYet::Locked,
    ];

    /// Has the file of `folders` stand so, and gives what brings it right.
    fn stands(self, folders: &Folders) -> Result<Box<dyn FnOnce() -> Result<()>>> {
        let file = folders.file();
        match self {
            NotYet::Missing => {}
            NotYet::Empty => drop(std::fs::File::create(&file)?),
            NotYet::WithNoKeeper => drop(SearchIndex::open(&file)?),
            NotYet::KeptByAnother => folders.are_kept_by("daemon-b")?,
            NotYet::OfAnOlderLayout => {
                folders.are_kept_by(JOINED)?;
                folders.by_hand()?.pragma_update(None, "user_version", 0)?;
            }
            NotYet::Locked => {
                folders.are_kept_by(JOINED)?;
                let another = locked(folders)?;
                return Ok(Box::new(move || {
                    drop(another);
                    Ok(())
                }));
            }
        }
        Ok(Box::new(move || keeps(JOINED, file)))
    }
}

/// Another process that lets no other read the file of words while it has it open.
fn locked(folders: &Folders) -> Result<Connection> {
    let another = folders.by_hand()?;
    another.execute_batch("PRAGMA locking_mode = EXCLUSIVE; UPDATE keeper SET instance_id = instance_id")?;
    Ok(another)
}

#[tokio::test]
async fn a_search_that_finds_its_daemons_file_goes_by_what_the_daemon_said_first_and_asks_it_nothing_more() -> Result<()>
{
    let folders = Folders::new()?;
    folders.are_kept_by(JOINED)?;
    let at_first = words(WordsLevel::CatchingUp, None);
    let daemon = MadeUpDaemon::says(said(at_first), || Ok(Some(said(words(WordsLevel::Current, None)))));
    assert_eq!(searched(&daemon, &folders, LONG).await?, at_first);
    assert_eq!(daemon.asked(), 0);
    Ok(())
}

#[tokio::test]
async fn a_file_that_comes_right_is_waited_for_and_the_search_goes_by_what_the_daemon_says_then() -> Result<()> {
    for not_yet in NotYet::ALL {
        let folders = Folders::new()?;
        let brought_right = not_yet.stands(&folders)?;
        let by_then = words(WordsLevel::CatchingUp, None);
        let at_first = said(words(WordsLevel::NotOpenYet, None));
        let daemon = MadeUpDaemon::says(at_first, move || Ok(Some(said(by_then))));
        let went_by = once_it_waits(searched(&daemon, &folders, LONG), brought_right);
        assert_eq!(went_by.await.with_context(|| format!("{not_yet:?}"))?, by_then, "{not_yet:?}");
        assert_eq!(daemon.asked(), 1, "{not_yet:?}");
    }
    Ok(())
}

#[tokio::test]
async fn a_file_that_does_not_come_right_ends_the_search_by_what_the_daemon_says_when_the_time_is_up() -> Result<()> {
    for not_yet in NotYet::ALL {
        let folders = Folders::new()?;
        let _not_brought_right = not_yet.stands(&folders)?;
        let at_first = said(words(WordsLevel::NotOpenYet, None));
        let daemon = MadeUpDaemon::says(at_first, || Ok(Some(said(words(WordsLevel::Current, None)))));
        let ended = ended(&daemon, &folders, SHORT).await?;
        let goes_by_the_second_answer = match not_yet {
            NotYet::OfAnOlderLayout => matches!(ended, Ended::OlderDaemon { .. }),
            NotYet::Locked => matches!(ended, Ended::Locked { .. }),
            _ => matches!(ended, Ended::AnotherFolder { .. }),
        };
        assert!(goes_by_the_second_answer, "{not_yet:?}: {ended}");
        assert_eq!(daemon.asked(), 1, "{not_yet:?}");
    }
    Ok(())
}

/// What is wrong with a file that is of no use, whoever keeps it and however long it is waited for.
#[derive(Debug, Clone, Copy)]
enum OfNoUse {
    OfANewerLayout,
    NotASearchIndex,
    Damaged,
    NotToBeRead,
}

#[tokio::test]
async fn a_file_that_no_wait_mends_ends_the_search_at_once_naming_it_and_the_data_folder() -> Result<()> {
    for of_no_use in [OfNoUse::OfANewerLayout, OfNoUse::NotASearchIndex, OfNoUse::Damaged, OfNoUse::NotToBeRead] {
        let folders = Folders::new()?;
        let file = folders.file();
        match of_no_use {
            OfNoUse::OfANewerLayout => {
                folders.are_kept_by(JOINED)?;
                folders.by_hand()?.pragma_update(None, "user_version", 1_000)?;
            }
            OfNoUse::NotASearchIndex => folders.by_hand()?.execute_batch("CREATE TABLE boats (name TEXT)")?,
            OfNoUse::Damaged => std::fs::write(&file, [7; 8_192])?,
            OfNoUse::NotToBeRead => {
                folders.are_kept_by(JOINED)?;
                std::fs::set_permissions(&file, Permissions::from_mode(0o000))?;
            }
        }
        let daemon = MadeUpDaemon::whose_words_are(words(WordsLevel::Current, None));
        // A search that waited would go on for longer than this.
        let ended = tokio::time::timeout(LONG.in_all / 2, ended(&daemon, &folders, LONG)).await;
        let ended = ended.with_context(|| format!("{of_no_use:?}: it is waited for"))??;
        assert!(matches!(ended, Ended::OfNoUse { .. }), "{of_no_use:?}: {ended}");
        let said = ended.to_string();
        assert!(said.contains(&file.display().to_string()), "{of_no_use:?}: {said}");
        let folder = format!(". This command goes by the data folder {}", folders.paths.data_dir.display());
        assert!(said.ends_with(&folder), "{of_no_use:?}: {said}");
        assert_eq!(daemon.asked(), 0, "{of_no_use:?}");
    }
    Ok(())
}

#[tokio::test]
async fn a_file_that_is_taken_over_or_laid_out_anew_after_the_look_is_searched_once_it_is_right_again() -> Result<()> {
    for (meanwhile, is_met) in
        [("UPDATE keeper SET instance_id = 'daemon-b'", "KeptByAnother"), ("PRAGMA user_version = 0", "OlderLayout")]
    {
        let folders = Folders::new()?;
        let file = folders.file();
        let times = Arc::new(AtomicUsize::new(0));
        let daemon = {
            let (file, times) = (file.clone(), Arc::clone(&times));
            MadeUpDaemon::says(said(words(WordsLevel::NotOpenYet, None)), move || {
                // The look has found the file right, and the search has not begun.
                if times.fetch_add(1, Ordering::SeqCst) == 0 {
                    Connection::open(&file)?.execute_batch(meanwhile)?;
                }
                Ok(Some(said(words(WordsLevel::CatchingUp, None))))
            })
        };
        let of_words = FileOfWords::kept_by(&daemon, &folders.paths, LONG)?;
        let met = Arc::new(std::sync::Mutex::new(Vec::new()));
        let searching = of_words.searched(|found| {
            let (met, file) = (Arc::clone(&met), file.clone());
            async move {
                let searched = search(&found);
                if let Err(error) = &searched {
                    met.lock().expect("what was met").push(format!("{error:?}"));
                    drop(found);
                    keeps(JOINED, file)?;
                }
                Ok(searched)
            }
        });
        let went_by = once_it_waits(searching, || folders.are_kept_by(JOINED)).await?;
        assert_eq!(went_by, words(WordsLevel::CatchingUp, None));
        let met = met.lock().expect("what was met");
        assert!(met.len() == 1 && met[0].contains(is_met), "{met:?}");
        assert_eq!(daemon.asked(), 2, "once for each wait");
    }
    Ok(())
}

#[tokio::test]
async fn a_search_that_begins_again_and_again_ends_within_the_one_time_it_has() -> Result<()> {
    let folders = Folders::new()?;
    folders.are_kept_by(JOINED)?;
    let daemon = MadeUpDaemon::whose_words_are(words(WordsLevel::Current, None));
    let of_words = FileOfWords::kept_by(&daemon, &folders.paths, SHORT)?;
    let file = folders.file();
    let taken_over =
        || SearchIndexError::KeptByAnother { path: file.clone(), keeper: Keeper { instance_id: "daemon-b".into() } };
    let searching = of_words.searched(|_| std::future::ready(Ok(Err::<(), _>(taken_over().into()))));
    let ended = tokio::time::timeout(Duration::from_secs(30), searching).await.context("it went on and on")?;
    let ended = ended.err().context("it was answered")?;
    assert!(matches!(ended.downcast_ref(), Some(Ended::AnotherFolder { .. })), "{ended:#}");
    Ok(())
}

#[tokio::test]
async fn a_daemon_that_is_gone_when_the_wait_ends_is_told_before_anything_else() -> Result<()> {
    let broken_off = || Err(anyhow!("the answer was broken off"));
    const STARTED_AGAIN: &str = "the daemon was started again while this search ran; search again";
    const STOPPED: &str = "the daemon stopped while this search ran; search again, which starts it";
    const NOT_ASKED: &str = "the daemon could not be asked how its search index stands; search again in a moment: the answer was broken off";
    type Says = fn() -> Result<Option<SearchSaid>>;
    let rows: [(Says, bool, bool, &str); 5] = [
        // What it says now, whether another runs in its place, whether the command is still joined to it, and what is
        // told.
        (|| Ok(None), false, false, STOPPED),
        (|| Ok(None), true, false, STARTED_AGAIN),
        (broken_off, true, true, STARTED_AGAIN),
        (broken_off, false, false, STOPPED),
        (broken_off, false, true, NOT_ASKED),
    ];
    for comes_right in [true, false] {
        for (says_now, was_started_again, is_joined, told) in rows {
            let folders = Folders::new()?;
            let mut daemon = MadeUpDaemon::says(said(words(WordsLevel::NotOpenYet, None)), says_now);
            (daemon.was_started_again, daemon.is_joined) = (was_started_again, is_joined);
            let searched = match comes_right {
                true => once_it_waits(searched(&daemon, &folders, LONG), || folders.are_kept_by(JOINED)).await,
                false => searched(&daemon, &folders, SHORT).await,
            };
            let error = searched.err().context("it was answered")?;
            assert_eq!(format!("{error:#}"), told, "{was_started_again}, {is_joined}, {comes_right}");
            let ended: Ended = error.downcast()?;
            assert_eq!(ended.lost_its_daemon(), told != NOT_ASKED);
            assert_eq!(daemon.asked(), 1);
        }
    }
    Ok(())
}
