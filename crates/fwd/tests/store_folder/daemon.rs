//! What the daemon does by what the data folder holds: it hosts a folder with its store, or one that
//! is fresh, and leaves the signpost at the store's former name; every other folder it refuses, with
//! what it found and what the person does next, and changes nothing in it.

use crate::{daemon_serve, listing, refusal_of_the_daemon, Folder, SIGNPOST_LINE, SQLITE_FILE_SUFFIXES};
use anyhow::Result;
use fwd_core::daemon::{self, Autostart, Client};
use fwd_core::model::{PrincipalKind, TaskView};
use fwd_core::ops::{self, CreateTask};
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

/// Where the store is, and where the signpost to it stands.
const STORE: &str = "store-0.10.sqlite";
const SIGNPOST: &str = "store.sqlite";

impl Folder {
    /// Starts `fwd daemon serve` on the folder, which must refuse it: it ends with a failure, says
    /// each of `said` on its standard error, and leaves every file of the folder as it was, with none
    /// added.
    fn is_refused(&self, said: &[&str]) -> Result<()> {
        let before = listing(&self.paths.data_dir)?;
        let error = refusal_of_the_daemon(&self.paths)?;
        for part in said {
            assert!(error.contains(part), "the refusal says {part:?}: {error}");
        }
        assert_eq!(listing(&self.paths.data_dir)?, before, "the folder is as it was");
        Ok(())
    }

    /// The path of `name` in the data folder, as a refusal names it.
    fn named(&self, name: &str) -> String {
        self.at(name).display().to_string()
    }

    /// Leaves in the folder what a start killed while SQLite made its store leaves, an empty file at the
    /// store's name and the journal of an empty database beside it, and gives what a refusal says of that
    /// journal: SQLite cuts to nothing a store it finds the journal beside, the store put back among them.
    fn with_the_journal_of_a_first_start(&self) -> Result<String> {
        let journal = format!("{STORE}-journal");
        self.put(STORE, "")?;
        std::fs::write(self.at(&journal), journal_header(0))?;
        Ok(format!("move {} out of the folder, deleting nothing, before you put any store there", self.named(&journal)))
    }

    /// A client of the daemon that this starts on the folder.
    async fn hosted(&self) -> Result<Client> {
        let spawn = Autostart::Spawn { daemon_bin: PathBuf::from(env!("CARGO_BIN_EXE_fwd")) };
        daemon::ensure_daemon(&self.paths, &self.project, spawn).await
    }

    /// Starts the daemon on the folder, which hosts it and leaves the store and the signpost to it
    /// there, and nothing half written; then stops it.
    async fn is_hosted_and_signposted(&self) -> Result<()> {
        drop(self.hosted().await?);
        assert!(daemon::stop(&self.paths).await?);
        self.has_its_store_and_signpost()
    }

    fn has_its_store_and_signpost(&self) -> Result<()> {
        assert!(std::fs::read(self.at(STORE))?.starts_with(b"SQLite format 3\0"), "the store is a database");
        assert!(
            std::fs::read_to_string(self.at(SIGNPOST))?.starts_with(SIGNPOST_LINE),
            "the signpost says where it is"
        );
        assert!(!self.at("store.sqlite.tmp").exists(), "no draft of the signpost is left");
        for suffix in SQLITE_FILE_SUFFIXES {
            assert!(!self.at(&format!("{SIGNPOST}{suffix}")).exists(), "nothing of a database is beside the signpost");
        }
        Ok(())
    }

    /// The titles of the project's tasks, once a task titled `title` is added.
    async fn titles_with(&self, title: &str) -> Result<Vec<String>> {
        let client = self.hosted().await?;
        add_task(&client, title).await?;
        let tasks = client.graph.all::<TaskView>().await?;
        let mut titles = Vec::new();
        for task in &tasks {
            titles.push(ops::describe(&client.graph, task.id()).await?.expect("the task is there").1);
        }
        titles.sort();
        drop(client);
        assert!(daemon::stop(&self.paths).await?);
        Ok(titles)
    }
}

async fn add_task(client: &Client, title: &str) -> Result<()> {
    let me = ops::ensure_principal(&client.graph, "ines", "Ines", PrincipalKind::Human, None).await?;
    ops::create_task(&client.graph, me, CreateTask { title: title.into(), ..Default::default() }).await?;
    Ok(())
}

#[test]
fn a_store_of_the_former_format_alone_is_refused_with_how_it_is_served_and_converted() -> Result<()> {
    let folder = Folder::new()?;
    folder.put_database(SIGNPOST)?;
    let store = folder.named(SIGNPOST);
    let said = [
        store.as_str(),
        "of the format before Ankurah 0.10",
        "commit bf9443ec",
        "convert it with fwd-store-convert-0-10",
    ];
    folder.is_refused(&said)?;
    folder.with_each_foreign_thing(STORE, |found| {
        folder.is_refused(&[&said[..], &[&folder.named(STORE), found]].concat())
    })
}

#[test]
fn a_store_of_each_format_is_refused_and_neither_is_chosen() -> Result<()> {
    let folder = Folder::new()?;
    folder.put_database(SIGNPOST)?;
    folder.put_database(STORE)?;
    folder.is_refused(&[
        &format!("{} of the format before Ankurah 0.10", folder.named(SIGNPOST)),
        &format!("{} of the format that began with it", folder.named(STORE)),
        "move the one that is not this folder's store out of the folder",
    ])
}

#[tokio::test]
async fn a_fresh_folder_is_given_its_store_and_the_signpost_and_is_hosted_again_with_its_records() -> Result<()> {
    let folder = Folder::new()?;
    assert_eq!(folder.titles_with("first").await?, ["first"]);
    folder.has_its_store_and_signpost()?;
    let signpost = std::fs::read(folder.at(SIGNPOST))?;
    assert_eq!(folder.titles_with("second").await?, ["first", "second"]);
    assert_eq!(std::fs::read(folder.at(SIGNPOST))?, signpost, "a start on a signposted store leaves the signpost");
    Ok(())
}

#[tokio::test]
async fn a_store_whose_signpost_is_reworded_after_its_first_line_is_hosted() -> Result<()> {
    let folder = Folder::new()?;
    folder.is_hosted_and_signposted().await?;
    let reworded = format!("{SIGNPOST_LINE}as another build words it\n");
    folder.put(SIGNPOST, &reworded)?;
    folder.is_hosted_and_signposted().await?;
    assert_eq!(std::fs::read_to_string(folder.at(SIGNPOST))?, reworded);
    Ok(())
}

#[test]
fn a_signpost_to_a_store_that_is_not_there_is_refused_and_no_store_is_made() -> Result<()> {
    let folder = Folder::new()?;
    folder.put_signpost()?;
    let refused_over = |found: &str| {
        folder.is_refused(&[
            &format!("{} says that this folder's store is {}", folder.named(SIGNPOST), folder.named(STORE)),
            found,
            "Put that store back at its name, or restore a backup into a new folder",
        ])
    };
    refused_over("there is nothing")?;
    folder.with_each_foreign_thing(STORE, |found| refused_over(found))?;
    refused_over(&folder.with_the_journal_of_a_first_start()?)
}

/// A folder of projects that cannot be searched may hold a hosted project's, so the daemon ends there and
/// makes no store: with one made, the next start would find it with its signpost and host it, empty.
#[cfg(unix)]
#[test]
fn a_folder_of_projects_that_cannot_be_searched_ends_the_start_and_no_store_is_made() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let folder = Folder::new()?;
    let hosted = folder.paths.storage_dir(&folder.project);
    std::fs::create_dir_all(&hosted)?;
    let before = listing(&folder.paths.data_dir)?;
    let allow = |mode| std::fs::set_permissions(folder.at("projects"), std::fs::Permissions::from_mode(mode));
    allow(0o000)?;
    let refused = refusal_of_the_daemon(&folder.paths);
    allow(0o755)?;
    let error = refused?;
    assert!(error.contains(&format!("looking at {}", hosted.display())), "{error}");
    assert_eq!(listing(&folder.paths.data_dir)?, before, "the folder is as it was");
    Ok(())
}

/// The daemon makes a project's folder only once its store is open, so one in a folder with neither the
/// store nor the signpost says that the records are somewhere else. The store put back is hosted.
#[tokio::test]
async fn a_folder_that_lost_its_store_and_the_signpost_is_refused_and_no_store_is_made() -> Result<()> {
    let folder = Folder::new()?;
    assert_eq!(folder.titles_with("first").await?, ["first"]);
    let kept = folder.root.path().join("kept.sqlite");
    std::fs::rename(folder.at(STORE), &kept)?;
    std::fs::remove_file(folder.at(SIGNPOST))?;
    let refused_over = |found: &str| {
        folder.is_refused(&[
            &format!(
                "neither the store {} nor the signpost to it, {}, is there",
                folder.named(STORE),
                folder.named(SIGNPOST)
            ),
            &folder.paths.storage_dir(&folder.project).display().to_string(),
            found,
            "Put that store back at its name, or restore a backup into a new folder",
        ])
    };
    refused_over("there is nothing")?;
    folder.with_each_foreign_thing(STORE, |found| refused_over(found))?;
    let log = format!("{STORE}-wal");
    folder.put(&log, "the last writes")?;
    refused_over(&format!("What SQLite kept beside it, {}, belongs to the store", folder.named(&log)))?;
    std::fs::remove_file(folder.at(&log))?;
    refused_over(&folder.with_the_journal_of_a_first_start()?)?;
    std::fs::remove_file(folder.at(&format!("{STORE}-journal")))?;

    std::fs::rename(&kept, folder.at(STORE))?;
    assert_eq!(folder.titles_with("second").await?, ["first", "second"]);
    folder.has_its_store_and_signpost()
}

#[test]
fn a_file_at_the_signposts_name_that_is_neither_a_store_nor_the_signpost_is_refused() -> Result<()> {
    for with_store in [false, true] {
        let folder = Folder::new()?;
        if with_store {
            folder.put_database(STORE)?;
        }
        let way_on = format!("move {} out of the folder, and delete nothing", folder.named(SIGNPOST));
        folder.with_each_foreign_thing(SIGNPOST, |found| folder.is_refused(&[found, &way_on]))?;
        folder.put(SIGNPOST, "fwd store: store-0.11.sqlite\nof some later build\n")?;
        folder.is_refused(&["\"fwd store: store-0.11.sqlite\"", &way_on])?;
    }
    Ok(())
}

#[test]
fn a_file_of_a_database_beside_the_signpost_or_beside_nothing_is_refused() -> Result<()> {
    for suffix in SQLITE_FILE_SUFFIXES {
        let file = format!("{SIGNPOST}{suffix}");
        for (with_signpost, with_store) in [(false, false), (false, true), (true, true)] {
            let folder = Folder::new()?;
            if with_signpost {
                folder.put_signpost()?;
            }
            if with_store {
                folder.put_database(STORE)?;
            }
            let way_on = format!("move {} out of the folder, and delete nothing", folder.named(&file));
            for text in ["", "the writes of a store that is gone"] {
                folder.put(&file, text)?;
                folder.is_refused(&["is a file SQLite keeps beside a database", &way_on])?;
            }
        }
    }
    Ok(())
}

#[tokio::test]
async fn an_empty_file_at_the_stores_name_with_nothing_else_is_a_fresh_folder() -> Result<()> {
    let folder = Folder::new()?;
    folder.put(STORE, "")?;
    folder.is_hosted_and_signposted().await
}

/// What SQLite 3.46.0 writes first into the rollback journal of a statement on a database of
/// `former_pages` pages: no magic number and no count of the pages in it until it is synced, a nonce,
/// the database's size before the statement, and the size of a sector and of a page.
fn journal_header(former_pages: u32) -> [u8; 512] {
    let mut header = [0; 512];
    header[12..16].copy_from_slice(&[0xe5, 0x25, 0xfb, 0xfa]);
    header[16..20].copy_from_slice(&former_pages.to_be_bytes());
    header[20..24].copy_from_slice(&512u32.to_be_bytes());
    header[24..28].copy_from_slice(&4096u32.to_be_bytes());
    header
}

/// The first statement on a new store makes its first page under a rollback journal. A daemon killed
/// there leaves the store's file empty and the journal's header beside it, or as much of the header as was
/// written.
#[tokio::test]
async fn a_folder_left_by_a_start_killed_while_sqlite_made_the_store_is_a_fresh_folder() -> Result<()> {
    for written in [&journal_header(0)[..], &journal_header(0)[..12]] {
        let folder = Folder::new()?;
        folder.put(STORE, "")?;
        std::fs::write(folder.at(&format!("{STORE}-journal")), written)?;
        folder.is_hosted_and_signposted().await?;
    }
    Ok(())
}

/// A journal over a database that had pages holds them as they were before its last statement, and is
/// no first start's: the store it belongs to was emptied since.
#[test]
fn a_rollback_journal_of_a_store_with_pages_beside_an_empty_file_is_refused() -> Result<()> {
    let folder = Folder::new()?;
    let journal = format!("{STORE}-journal");
    let way_on = format!("move {} out of the folder, and delete nothing", folder.named(&journal));
    folder.put(STORE, "")?;
    let page = [1u32.to_be_bytes().as_slice(), &[b'r'; 4096], &[0; 4]].concat();
    std::fs::write(folder.at(&journal), [&journal_header(2)[..], &page].concat())?;
    folder.is_refused(&["is a file SQLite keeps beside a database", &way_on])?;
    std::fs::remove_file(folder.at(&journal))?;
    std::fs::create_dir(folder.at(&journal))?;
    folder.is_refused(&["is a file SQLite keeps beside a database", &way_on])
}

#[test]
fn a_text_or_a_folder_at_the_stores_name_with_no_signpost_is_refused_and_none_is_written() -> Result<()> {
    let folder = Folder::new()?;
    let way_on = format!("move {} out of the folder, and delete nothing", folder.named(STORE));
    folder.put(STORE, "a note of someone's\n")?;
    folder.is_refused(&["\"a note of someone's\"", &way_on])?;
    std::fs::remove_file(folder.at(STORE))?;
    std::fs::create_dir(folder.at(STORE))?;
    folder.is_refused(&["a folder", &way_on])
}

#[tokio::test]
async fn a_file_of_a_database_beside_no_store_is_refused_when_it_holds_something_and_is_nothing_when_empty(
) -> Result<()> {
    for suffix in SQLITE_FILE_SUFFIXES {
        let folder = Folder::new()?;
        let file = format!("{STORE}{suffix}");
        let way_on = format!("move {} out of the folder, and delete nothing", folder.named(&file));
        folder.put(&file, "the writes of a store that is gone")?;
        folder.is_refused(&["is a file SQLite keeps beside a database", &way_on])?;
        folder.put(STORE, "")?;
        folder.is_refused(&["is a file SQLite keeps beside a database", &way_on])?;
        std::fs::remove_file(folder.at(STORE))?;

        folder.put(&file, "")?;
        folder.is_hosted_and_signposted().await?;
    }
    Ok(())
}

/// A data folder whose every project still has its records in a store of its own, as the per-project
/// build left it, is given neither a store nor a signpost: it stays as that build, and the tool that
/// moves its stores, expect it. An empty file at the store's name is no store, and changes nothing of
/// that.
#[test]
fn a_folder_whose_every_project_has_a_store_of_its_own_is_refused_and_left_as_it_was() -> Result<()> {
    let folder = Folder::new()?;
    folder.put_the_projects_own_store()?;
    let said = [
        "still in a store of its own",
        "is of the format before Ankurah 0.10, and fwd-store-convert-0-10 converts it after",
    ];
    folder.is_refused(&said)?;
    folder.put(STORE, "")?;
    folder.is_refused(&said)
}

/// The one store of the former format holds what the projects' own stores held before they were moved
/// into it, so the folder is one to convert, and no longer one whose stores are to be moved.
#[test]
fn a_store_of_the_former_format_beside_projects_own_stores_is_refused_as_the_former_store() -> Result<()> {
    let folder = Folder::new()?;
    folder.put_the_projects_own_store()?;
    folder.put_database(SIGNPOST)?;
    folder.is_refused(&["is a store of the format before Ankurah 0.10", "convert it with fwd-store-convert-0-10"])
}

/// A start that ends between making its store and writing the signpost, or while it writes the
/// signpost's draft, leaves a store with nothing at the former name. The test makes that folder from
/// one whose daemon was told to stop.
#[tokio::test]
async fn a_store_without_its_signpost_is_hosted_and_given_one() -> Result<()> {
    let folder = Folder::new()?;
    assert_eq!(folder.titles_with("first").await?, ["first"]);
    std::fs::remove_file(folder.at(SIGNPOST))?;
    folder.put("store.sqlite.tmp", "fwd sto")?;
    assert_eq!(folder.titles_with("second").await?, ["first", "second"]);
    folder.has_its_store_and_signpost()
}

/// The signpost says that the folder's store is one this build reads, so none is written to a store
/// its node refuses. A store of the former format under the new name is such a store, and no build here
/// makes one: one with an entry of its catalog spoiled stands for it.
#[tokio::test]
async fn a_store_the_daemons_node_refuses_is_given_no_signpost() -> Result<()> {
    let folder = Folder::new()?;
    folder.is_hosted_and_signposted().await?;
    std::fs::remove_file(folder.at(SIGNPOST))?;
    let store = rusqlite::Connection::open(folder.at(STORE))?;
    let entry = "id = (SELECT id FROM _ankurah_model LIMIT 1)";
    assert_eq!(store.execute(&format!("UPDATE _ankurah_entity SET state_buffer = x'00' WHERE {entry}"), [])?, 1);
    drop(store);
    let error = refusal_of_the_daemon(&folder.paths)?;
    assert!(error.contains("starting a node over the store"), "{error}");
    assert!(!folder.at(SIGNPOST).exists());
    Ok(())
}

/// Without its signpost a store is hosted by no daemon, since an older build would make a store of its
/// own beside it. A folder at the name of the signpost's draft keeps it from being written. The store is
/// made before it, so that a start that ends between the two leaves no signpost to a store that is not
/// there, which every later start would refuse.
#[tokio::test]
async fn a_start_that_cannot_write_the_signpost_ends_naming_it_once_the_store_is_made() -> Result<()> {
    let folder = Folder::new()?;
    std::fs::create_dir(folder.at("store.sqlite.tmp"))?;
    let error = refusal_of_the_daemon(&folder.paths)?;
    assert!(error.contains(&format!("could not be written at {}", folder.named(SIGNPOST))), "{error}");
    assert!(std::fs::read(folder.at(STORE))?.starts_with(b"SQLite format 3\0"), "the store was made first");
    assert!(!folder.at(SIGNPOST).exists());
    std::fs::remove_dir(folder.at("store.sqlite.tmp"))?;
    folder.is_hosted_and_signposted().await
}

/// The name of the signpost's draft is one a person may have given a copy of a store, and no backup
/// keeps a file of that ending.
#[tokio::test]
async fn a_database_at_the_name_of_the_signposts_draft_stays_and_the_start_ends_naming_it() -> Result<()> {
    let folder = Folder::new()?;
    let draft = "store.sqlite.tmp";
    folder.put_database(draft)?;
    let kept = std::fs::read(folder.at(draft))?;
    let error = refusal_of_the_daemon(&folder.paths)?;
    assert!(error.contains(&format!("could not be written at {}", folder.named(SIGNPOST))), "{error}");
    assert!(error.contains(&format!("{} has the name of the signpost's draft", folder.named(draft))), "{error}");
    assert!(error.contains("move it out of the folder, and delete nothing"), "{error}");
    assert_eq!(std::fs::read(folder.at(draft))?, kept);
    assert!(!folder.at(SIGNPOST).exists());
    std::fs::remove_file(folder.at(draft))?;
    folder.is_hosted_and_signposted().await
}

/// What the folder holds is read under the lifetime lock: beside a daemon that holds it, another one
/// ends quietly and reads nothing. The folder here is one it would refuse.
#[test]
fn a_second_daemon_ends_quietly_before_it_reads_the_folder() -> Result<()> {
    let folder = Folder::new()?;
    folder.put_signpost()?;
    let _held = daemon::try_lock(&folder.paths.lifetime_lock())?.expect("the lock is free");
    let out = daemon_serve(&folder.paths).output()?;
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    Ok(())
}

/// A daemon that is killed, or whose machine loses power, leaves its last writes in the write-ahead log
/// beside the store. The next one hosts the folder with them, also where the signpost is not there.
#[tokio::test]
async fn a_store_whose_daemon_was_killed_is_hosted_with_the_writes_in_its_log() -> Result<()> {
    for signposted in [true, false] {
        let folder = Folder::new()?;
        let client = folder.hosted().await?;
        add_task(&client, "first").await?;
        assert!(Command::new("kill").args(["-9", &client.pf.pid.to_string()]).status()?.success());
        drop(client);
        while daemon::daemon_alive(&folder.paths)? {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(std::fs::metadata(folder.at(&format!("{STORE}-wal")))?.len() > 0, "the writes are in the log");
        if !signposted {
            std::fs::remove_file(folder.at(SIGNPOST))?;
        }
        assert_eq!(folder.titles_with("second").await?, ["first", "second"]);
        folder.has_its_store_and_signpost()?;
    }
    Ok(())
}

/// A command that starts the daemon on a folder it refuses says that the daemon ended and where its
/// log is, which holds the refusal. Besides that log, the command writes no file: the index and its
/// lock were there, and the store's files and the signpost are as they were.
#[tokio::test]
async fn a_command_that_starts_the_daemon_on_a_refused_folder_names_the_log_that_holds_the_refusal() -> Result<()> {
    let folder = Folder::new()?;
    folder.put_signpost()?;
    let before = listing(&folder.paths.data_dir)?;
    let ended = folder.hosted().await.err().expect("no daemon hosts the folder");
    let log = folder.paths.log_path();
    let said = format!("{ended:#}");
    assert!(said.contains("the daemon this command started ended before it answered"), "{said}");
    assert!(said.contains(&log.display().to_string()), "{said}");
    let logged = std::fs::read_to_string(&log)?;
    assert!(logged.contains("Put that store back at its name"), "{logged}");
    let mut after = listing(&folder.paths.data_dir)?;
    assert!(after.remove("daemon.log").is_some());
    assert_eq!(after, before);
    assert!(before.contains_key("projects.toml") && before.contains_key("projects.toml.lock"), "{before:?}");
    Ok(())
}
