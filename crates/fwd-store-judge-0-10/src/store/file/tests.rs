use std::path::Path;

use rusqlite::Connection;

use super::{FileError, StoreFile};
use crate::test_stores::small_store::Things;

fn beside(path: &Path, ending: &str) -> std::path::PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(ending);
    name.into()
}

#[test]
fn a_store_that_was_not_closed_is_refused() {
    let folder = tempfile::tempdir().unwrap();
    let path = Things::new().write(folder.path());
    for ending in ["-wal", "-shm", "-journal"] {
        let sidecar = beside(&path, ending);
        std::fs::write(&sidecar, "").unwrap();
        assert!(matches!(StoreFile::open(&path), Err(FileError::NotClosed(found)) if found == sidecar));
        std::fs::remove_file(&sidecar).unwrap();
    }
    assert!(StoreFile::open(&path).is_ok());
}

#[test]
fn a_store_beside_which_a_name_cannot_be_looked_up_is_refused() {
    let folder = tempfile::tempdir().unwrap();
    // With `-journal` after it the name has more than the 255 bytes that a file system takes.
    let path = folder.path().join("s".repeat(250));
    std::fs::rename(Things::new().write(folder.path()), &path).unwrap();
    let refused = StoreFile::open(&path).err();
    assert!(
        matches!(&refused, Some(FileError::Unread { path: found, .. }) if *found == beside(&path, "-journal")),
        "{refused:?}"
    );
}

#[test]
fn reading_a_store_writes_nothing_into_its_folder_whatever_the_folder_is_called() {
    let folder = tempfile::tempdir().unwrap();
    let named = folder.path().join("what is 100% #1?");
    std::fs::create_dir(&named).unwrap();
    let path = Things::new().write(&named);
    let before = std::fs::read(&path).unwrap();
    let file = StoreFile::open(&path).unwrap();
    assert_eq!(file.events().unwrap().len(), 10);
    assert_eq!(file.integrity().unwrap(), ["ok"]);
    assert_eq!(std::fs::read_dir(&named).unwrap().count(), 1);
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

#[test]
fn a_file_that_is_not_there_or_is_no_store_is_refused() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("store.sqlite");
    assert!(matches!(StoreFile::open(&path), Err(FileError::Absent(_))));
    assert!(!path.exists());
    std::fs::write(&path, "fwd store: another file\n").unwrap();
    assert!(matches!(StoreFile::open(&path), Err(FileError::Sqlite { .. })));
}

#[test]
fn a_store_of_another_protocol_version_is_refused() {
    let folder = tempfile::tempdir().unwrap();
    let path = Things::new().write(folder.path());
    let file = Connection::open(&path).unwrap();
    file.execute(r#"UPDATE "_ankurah_meta" SET "value" = '2'"#, []).unwrap();
    assert!(matches!(StoreFile::open(&path), Err(FileError::Version { found: Some(two), .. }) if two == "2"));
    file.execute(r#"DELETE FROM "_ankurah_meta""#, []).unwrap();
    assert!(matches!(StoreFile::open(&path), Err(FileError::Version { found: None, .. })));
}
