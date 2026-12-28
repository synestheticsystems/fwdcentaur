//! A backup of a folder the daemon refuses, and a restore of one: the backup keeps every byte that is
//! there and says what it found, but for a store of the format before Ankurah 0.10, which it refuses
//! to open; and a restore says that the daemon will refuse the folder it wrote.

use crate::command::fwd_in;
use crate::{listing, refusal_of_the_daemon, Folder, SIGNPOST_LINE};
use anyhow::Result;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::Output;

/// `fwd admin` with `args`, its output in `format`, on `folder`.
fn admin(folder: &Folder, format: &str, args: &[&str]) -> Result<Output> {
    Ok(fwd_in(format, &folder.paths, &[&["admin"], args].concat()).output()?)
}

fn printed(out: &Output) -> String {
    assert!(out.status.success(), "fwd failed: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// Backs the folder up, restores the backup into a new folder, and holds of both that they say
/// `found` and `way_on`; the backup's folder.
fn backed_up_and_restored(folder: &Folder, found: &str, way_on: &str) -> Result<PathBuf> {
    let before = listing(&folder.paths.data_dir)?;
    let taken: Value = serde_json::from_str(&printed(&admin(folder, "json", &["backup"])?))?;
    let refused = taken["folder_refused"].as_str().expect("the backup says that the daemon refuses the folder");
    assert!(refused.contains(found) && refused.contains(way_on), "{refused}");
    let text = printed(&admin(folder, "text", &["backup"])?);
    assert!(
        text.contains(&format!(
            "The daemon does not host this data folder, whose files are copied as they are: {refused}."
        )),
        "{text}"
    );
    assert_eq!(listing(&folder.paths.data_dir)?, before, "the folder is as it was");

    let backup = PathBuf::from(taken["backup"].as_str().expect("the backup's folder"));
    let into = folder.root.path().join("restored");
    let args = ["restore", backup.to_str().expect("utf-8"), "--into", into.to_str().expect("utf-8")];
    let text = printed(&admin(folder, "text", &args)?);
    assert!(text.contains("The daemon does not host it: ") && text.contains(way_on), "{text}");
    assert!(!text.contains("To open it without"), "it sends no one to a folder the daemon refuses: {text}");
    assert!(refusal_of_the_daemon(&folder.root.paths("restored-run", "restored"))?.contains(way_on));

    std::fs::remove_dir_all(&into)?;
    let restored: Value = serde_json::from_str(&printed(&admin(folder, "json", &args)?))?;
    let refused = restored["folder_refused"].as_str().expect("the restore says that the daemon refuses the folder");
    assert!(refused.contains(found) && refused.contains(way_on), "{refused}");
    std::fs::remove_dir_all(&into)?;
    Ok(backup)
}

/// Every file of the data folder that is no lock is in the backup byte for byte.
fn holds_every_file(folder: &Folder, backup: &Path) -> Result<()> {
    let mut there = listing(&folder.paths.data_dir)?;
    assert!(there.remove("projects.toml.lock").is_some());
    let mut copied = listing(backup)?;
    assert!(copied.remove("backup.json").is_some());
    assert_eq!(copied, there);
    Ok(())
}

#[test]
fn a_folder_with_a_store_of_the_former_format_is_not_backed_up() -> Result<()> {
    let folder = Folder::new()?;
    folder.put_database("store.sqlite")?;
    folder.put("store.sqlite-wal", "")?;
    for also_the_store in [false, true] {
        if also_the_store {
            folder.put_database("store-0.10.sqlite")?;
        }
        let before = listing(folder.root.path())?;
        let out = admin(&folder, "json", &["backup"])?;
        assert!(!out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
        let said = String::from_utf8_lossy(&out.stderr);
        let way_on = if also_the_store { "move the one that is not" } else { "convert it with fwd-store-convert-0-10" };
        assert!(said.contains("of the format before Ankurah 0.10") && said.contains(way_on), "{said}");
        assert_eq!(listing(folder.root.path())?, before, "nothing is changed, and no backup is made");
    }
    Ok(())
}

#[test]
fn a_folder_whose_store_is_gone_is_backed_up_as_it_is_and_the_restore_says_it_is_refused() -> Result<()> {
    let folder = Folder::new()?;
    folder.put_signpost()?;
    backed_up_and_restored(&folder, "there is nothing", "Put that store back at its name")?;
    folder.put("store-0.10.sqlite-wal", "the last writes")?;
    let way_on = "store-0.10.sqlite-wal, belongs to the store that stood there: leave it where it is if you put that very file back, and move it out of the folder, deleting nothing, before you put any other copy there";
    let backup = backed_up_and_restored(&folder, "there is nothing", way_on)?;
    holds_every_file(&folder, &backup)
}

#[test]
fn a_folder_with_a_log_of_no_database_is_backed_up_with_it_and_the_restore_says_it_is_refused() -> Result<()> {
    let folder = Folder::new()?;
    folder.put("store.sqlite-wal", "the only writes of a store that is gone")?;
    let way_on = "out of the folder, and delete nothing";
    let backup = backed_up_and_restored(&folder, "is a file SQLite keeps beside a database", way_on)?;
    holds_every_file(&folder, &backup)?;

    // Beside the store, which is copied through SQLite with every row, and not byte for byte.
    folder.put_database("store-0.10.sqlite")?;
    let backup = backed_up_and_restored(&folder, "is a file SQLite keeps beside a database", way_on)?;
    assert_eq!(std::fs::read(backup.join("store.sqlite-wal"))?, std::fs::read(folder.at("store.sqlite-wal"))?);
    let copy = rusqlite::Connection::open(backup.join("store-0.10.sqlite"))?;
    assert_eq!(copy.query_row("SELECT text FROM kept", [], |row| row.get::<_, String>(0))?, "a record");
    Ok(())
}

#[test]
fn a_folder_with_a_foreign_file_at_the_stores_name_is_backed_up_with_it() -> Result<()> {
    let folder = Folder::new()?;
    folder.put("store-0.10.sqlite", "a note of someone's\n")?;
    folder.put("store-0.10.sqlite-journal", "a journal")?;
    let backup = backed_up_and_restored(&folder, "\"a note of someone's\"", "out of the folder, and delete nothing")?;
    holds_every_file(&folder, &backup)
}

#[test]
fn a_backup_of_a_folder_the_daemon_hosts_has_neither_key_of_what_it_found() -> Result<()> {
    let folder = Folder::new()?;
    folder.put_signpost()?;
    folder.put_database("store-0.10.sqlite")?;
    let taken: Value = serde_json::from_str(&printed(&admin(&folder, "json", &["backup"])?))?;
    assert!(taken.get("folder_refused").is_none() && taken.get("other_format_left").is_none(), "{taken}");
    let backup = PathBuf::from(taken["backup"].as_str().expect("the backup's folder"));
    assert!(std::fs::read_to_string(backup.join("store.sqlite"))?.starts_with(SIGNPOST_LINE), "the signpost is copied");
    Ok(())
}

/// The person keeps the store in another folder, and the daemon hosts what the link leads to. The files
/// SQLite keeps beside a linked database lie beside the database, and not in the data folder. A log beside
/// the link is another store's, left where a store was moved away without it: SQLite would play it into the
/// copy, so the backup leaves it out and names it, since it may hold the only copy of its writes.
#[cfg(unix)]
#[test]
fn a_store_that_is_a_link_is_copied_as_the_database_it_leads_to_with_the_writes_still_in_its_log() -> Result<()> {
    let folder = Folder::new()?;
    folder.put_signpost()?;
    let elsewhere = folder.root.path().join("elsewhere.sqlite");
    let daemon = rusqlite::Connection::open(&elsewhere)?;
    daemon.pragma_update(None, "journal_mode", "WAL")?;
    daemon.execute_batch("CREATE TABLE kept (text TEXT); INSERT INTO kept VALUES ('a record')")?;
    std::os::unix::fs::symlink(&elsewhere, folder.at("store-0.10.sqlite"))?;
    let moved = folder.root.path().join("moved.sqlite");
    let other = rusqlite::Connection::open(&moved)?;
    other.pragma_update(None, "journal_mode", "WAL")?;
    other.execute_batch("CREATE TABLE kept (text TEXT); INSERT INTO kept VALUES ('of another store')")?;
    let log = folder.at("store-0.10.sqlite-wal");
    std::fs::copy(moved.with_extension("sqlite-wal"), &log)?;
    let log = log.canonicalize()?;

    let taken: Value = serde_json::from_str(&printed(&admin(&folder, "json", &["backup"])?))?;
    assert!(taken.get("folder_refused").is_none(), "the daemon hosts it: {taken}");
    assert_eq!(taken["beside_the_linked_store"], json!([log]), "{taken}");
    let text = printed(&admin(&folder, "text", &["backup"])?);
    assert!(text.contains(&format!("which is a link: {}. They stay", log.display())), "{text}");
    let store = taken["files"].as_array().expect("files").iter().find(|file| file["path"] == "store-0.10.sqlite");
    assert_eq!(store.expect("the store is in the backup")["database"], true, "{taken}");
    let copy = PathBuf::from(taken["backup"].as_str().expect("the backup's folder")).join("store-0.10.sqlite");
    assert!(copy.symlink_metadata()?.is_file(), "the database itself, and no link to it");
    assert!(!copy.with_extension("sqlite-wal").exists(), "the log beside the link is no part of the store");
    let copy = rusqlite::Connection::open(copy)?;
    assert_eq!(copy.query_row("SELECT text FROM kept", [], |row| row.get::<_, String>(0))?, "a record");
    Ok(())
}

#[test]
fn a_folder_whose_every_project_has_a_store_of_its_own_is_backed_up_and_the_restore_says_it_is_refused() -> Result<()> {
    let folder = Folder::new()?;
    let own = folder.put_the_projects_own_store()?;
    let backup =
        backed_up_and_restored(&folder, "still in a store of its own", "and fwd-store-convert-0-10 converts it after")?;
    let manifest: Value = serde_json::from_str(&std::fs::read_to_string(backup.join("backup.json"))?)?;
    assert_eq!(manifest["format"], 2, "this build's own format, though the stores in it are of the former one");
    let copy = rusqlite::Connection::open(backup.join(own))?;
    assert_eq!(copy.query_row("SELECT text FROM kept", [], |row| row.get::<_, String>(0))?, "a record");
    Ok(())
}

/// Restores a backup of format 1 that holds the index of `folder` and the database `store`, as a build
/// from before the store's format took it; what the restore says of the folder, and what the daemon
/// does. No build of this format writes such a backup, so this does, with a database of its own in the
/// store's place: what a real store of that format holds is not shown here.
fn restored_from_format_1(folder: &Folder, store: &str) -> Result<[String; 2]> {
    let backup = folder.root.path().join("earlier");
    let mut files = Vec::new();
    for name in ["projects.toml", store] {
        let bytes = std::fs::read(folder.at(name))?;
        let copy = backup.join(name);
        std::fs::create_dir_all(copy.parent().expect("a folder of the backup"))?;
        std::fs::write(copy, &bytes)?;
        let sha256 = format!("{:x}", Sha256::digest(&bytes));
        files.push(json!({"path": name, "bytes": bytes.len(), "sha256": sha256, "database": name == store}));
    }
    let manifest = json!({
        "format": 1, "taken": 1_766_000_000_000_i64, "host": "a-machine", "data_dir": folder.paths.data_dir,
        "projects": [folder.project], "files": files,
    });
    std::fs::write(backup.join("backup.json"), serde_json::to_vec(&manifest)?)?;

    let into = folder.root.path().join("restored");
    let args = ["restore", backup.to_str().expect("utf-8"), "--into", into.to_str().expect("utf-8")];
    let text = printed(&admin(folder, "text", &args)?);
    assert_eq!(std::fs::read(into.join(store))?, std::fs::read(folder.at(store))?);
    assert!(!text.contains("To open it without"), "it sends no one to a folder the daemon refuses: {text}");
    Ok([text, refusal_of_the_daemon(&folder.root.paths("restored-run", "restored"))?])
}

#[test]
fn a_backup_of_format_1_is_restored_and_its_folder_is_refused_as_one_of_the_former_format() -> Result<()> {
    let folder = Folder::new()?;
    folder.put_database("store.sqlite")?;
    for said in restored_from_format_1(&folder, "store.sqlite")? {
        assert!(said.contains("of the format before Ankurah 0.10"), "{said}");
        assert!(said.contains("convert it with fwd-store-convert-0-10"), "{said}");
    }
    Ok(())
}

#[test]
fn a_backup_of_format_1_with_each_projects_own_store_is_restored_and_its_folder_is_refused_as_not_moved() -> Result<()>
{
    let folder = Folder::new()?;
    let own = folder.put_the_projects_own_store()?;
    for said in restored_from_format_1(&folder, &own)? {
        assert!(said.contains("every project's records are still in a store of its own"), "{said}");
        assert!(said.contains("is not in this build: fwd's source holds it"), "{said}");
    }
    Ok(())
}
