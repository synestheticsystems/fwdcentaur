//! What is true of the file of any SQLite database.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};

use crate::files::{is_there, FileError};

/// What the name of a file ends with that SQLite keeps beside a database it has open: its
/// write-ahead log, its shared-memory file, its rollback journal.
const SIDECARS: [&str; 3] = ["-wal", "-shm", "-journal"];

/// The first file there is that SQLite keeps beside the database `path` while it is open.
pub fn sidecar_of(path: &Path) -> Result<Option<PathBuf>, FileError> {
    for suffix in SIDECARS {
        let mut beside = path.as_os_str().to_owned();
        beside.push(suffix);
        let beside = PathBuf::from(beside);
        if is_there(&beside)? {
            return Ok(Some(beside));
        }
    }
    Ok(None)
}

/// The database that SQLite keeps `file` beside, where it has the name of such a file.
pub fn database_beside(file: &Path) -> Option<PathBuf> {
    let name = file.as_os_str().as_bytes();
    let database = SIDECARS.iter().find_map(|suffix| name.strip_suffix(suffix.as_bytes()));
    database.map(|database| PathBuf::from(OsStr::from_bytes(database)))
}

/// Opens a database only to read it, as a file nothing else is writing: SQLite takes no lock and
/// makes no file beside it. It passes over a write-ahead log, so the caller has made sure that none
/// is there, or looks for nothing that one could hold.
pub fn open_immutable(path: &Path) -> Result<Connection, rusqlite::Error> {
    // SQLite reads `?` and `#` in such a name as the start of its query or fragment, and `%` as an escape.
    let mut uri = String::from("file:");
    for byte in path.as_os_str().as_encoded_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => uri.push(*byte as char),
            _ => uri.push_str(&format!("%{byte:02X}")),
        }
    }
    uri.push_str("?immutable=1&mode=ro");
    Connection::open_with_flags(uri, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;

    use tempfile::TempDir;

    use super::*;

    #[test]
    fn a_file_that_sqlite_keeps_beside_an_open_database_is_found_by_any_of_its_names() {
        let scratch = TempDir::new().unwrap();
        let store = scratch.path().join("store.sqlite");
        assert_eq!((sidecar_of(&store).unwrap(), database_beside(&store)), (None, None));
        for suffix in ["-wal", "-shm", "-journal"] {
            let beside = scratch.path().join(format!("store.sqlite{suffix}"));
            assert_eq!(database_beside(&beside).as_ref(), Some(&store));
            fs::write(&beside, "").unwrap();
            assert_eq!(sidecar_of(&store).unwrap().as_ref(), Some(&beside));
            fs::remove_file(&beside).unwrap();
            // SQLite would write through a link that leads nowhere yet.
            symlink(scratch.path().join("nowhere"), &beside).unwrap();
            assert_eq!(sidecar_of(&store).unwrap().as_ref(), Some(&beside));
            fs::remove_file(&beside).unwrap();
        }
    }

    #[test]
    fn a_database_is_opened_whatever_characters_its_path_holds_and_nothing_is_made_beside_it() {
        let scratch = TempDir::new().unwrap();
        let odd = scratch.path().join("a b?c#d%41é");
        fs::create_dir(&odd).unwrap();
        let store = odd.join("store.sqlite");
        Connection::open(&store).unwrap().execute_batch("CREATE TABLE a (b); INSERT INTO a VALUES (7)").unwrap();
        let opened = open_immutable(&store).unwrap();
        assert_eq!(opened.query_row("SELECT b FROM a", [], |row| row.get(0)), Ok(7));
        assert!(opened.execute("INSERT INTO a VALUES (8)", []).is_err());
        assert_eq!(fs::read_dir(&odd).unwrap().count(), 1);
    }
}
