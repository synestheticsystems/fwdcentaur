//! The search index's file: opening it to fill it or to search it, and what of a file that stands at the path
//! is refused.

mod layout;
mod only_filler;

pub(super) use layout::TOKENIZER;
pub(super) use only_filler::OnlyFiller;

use super::{SearchIndex, SearchIndexError};
use layout::Found;
use rusqlite::{Connection, OpenFlags};
use std::path::Path;
use std::time::Duration;

/// How long a connection waits at a lock another holds before it gives up. It is rusqlite's own
/// default, set here all the same so that sharing the file does not rest on a default.
const WAIT_AT_A_LOCK: Duration = Duration::from_secs(5);

impl SearchIndex {
    /// Opens the search index at `path` to fill it, making the file, the folder it is in and its
    /// tables on first use. A search index laid out by an older build is emptied and given this
    /// build's tables. One that another process has open to fill, one laid out by a newer build and
    /// a SQLite file that is no search index are refused and left as they are.
    pub fn open(path: &Path) -> Result<SearchIndex, SearchIndexError> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)
                .map_err(|source| SearchIndexError::Folder { folder: folder.to_path_buf(), source })?;
        }
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let conn = Connection::open_with_flags(path, flags)
            .map_err(|source| SearchIndexError::Open { path: path.to_path_buf(), source })?;
        let mut index = SearchIndex { conn, path: path.to_path_buf(), _only_filler: None };
        index.wait_at_locks()?;
        // Looked at first, so that nothing is made beside a file that is not to be filled.
        index.refuse_to_fill(index.reading(layout::found)?)?;
        index._only_filler = Some(OnlyFiller::of(path)?);
        let found = index.writing(layout::lay_out)?;
        index.refuse_to_fill(found)?;
        let settled = (|conn: &Connection| {
            conn.pragma_update(None, "journal_mode", "WAL")?;
            // Every change is one small transaction, and the file is derived data: in WAL mode
            // this syncs at a checkpoint and not at each commit. A power cut can then take the
            // last commits, never the file's soundness, and what it took is written again when
            // the records are next compared with the store.
            conn.pragma_update(None, "synchronous", "NORMAL")
        })(&index.conn);
        settled.map_err(|source| index.failed(source))?;
        Ok(index)
    }

    /// An error for a file whose content says that this build does not fill it.
    fn refuse_to_fill(&self, found: Found) -> Result<(), SearchIndexError> {
        let path = self.path.clone();
        match found {
            Found::Nothing | Found::ThisBuilds | Found::OlderBuilds(_) => Ok(()),
            Found::NewerBuilds(found) => Err(SearchIndexError::NewerLayout { path, found, built: layout::LAYOUT }),
            Found::NotASearchIndex => Err(SearchIndexError::NotASearchIndex { path }),
        }
    }

    /// Opens the search index at `path` to read only, which is how a search opens it: it makes
    /// no search index, and it empties none, so one that is missing, being made or of another
    /// build's layout is an error that says so. SQLite itself makes two files beside the search index
    /// to read it, with `-shm` and `-wal` after its name, which stay when a search is the last to
    /// close it.
    pub fn open_read_only(path: &Path) -> Result<SearchIndex, SearchIndexError> {
        // SQLite says of a missing file only that it could not be opened, as it says of one that may
        // not be read. So this is asked, and first: the file may be made while SQLite answers.
        if matches!(path.try_exists(), Ok(false)) {
            return Err(SearchIndexError::Missing { path: path.to_path_buf() });
        }
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let conn = Connection::open_with_flags(path, flags)
            .map_err(|source| SearchIndexError::Open { path: path.to_path_buf(), source })?;
        let index = SearchIndex { conn, path: path.to_path_buf(), _only_filler: None };
        index.wait_at_locks()?;
        index.refuse_to_search()?;
        Ok(index)
    }

    /// An error for a file whose content says that this build does not search it. It is looked at as a search
    /// opens the file, and again in the read that answers it: another build may have laid it out meanwhile.
    pub(super) fn refuse_to_search(&self) -> Result<(), SearchIndexError> {
        let found = self.reading(layout::found)?;
        let (path, built) = (self.path.clone(), layout::LAYOUT);
        match found {
            Found::ThisBuilds => Ok(()),
            // Whoever makes the file makes it empty and then lays it out.
            Found::Nothing => Err(SearchIndexError::BeingMade { path }),
            Found::OlderBuilds(found) => Err(SearchIndexError::OlderLayout { path, found, built }),
            Found::NewerBuilds(found) => Err(SearchIndexError::NewerLayout { path, found, built }),
            Found::NotASearchIndex => Err(SearchIndexError::NotASearchIndex { path }),
        }
    }

    fn wait_at_locks(&self) -> Result<(), SearchIndexError> {
        self.conn.busy_timeout(WAIT_AT_A_LOCK).map_err(|source| self.failed(source))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search_index::made_up::{self, Tested};

    #[test]
    fn the_file_is_made_with_its_folder_and_opened_as_several_processes_can_share_it() -> Tested {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("not/yet/there/search.sqlite");
        let index = SearchIndex::open(&path)?;
        assert!(path.is_file());
        let mode: String = index.conn.pragma_query_value(None, "journal_mode", |row| row.get(0))?;
        assert_eq!(mode, "wal");
        let waits_ms: i64 = index.conn.pragma_query_value(None, "busy_timeout", |row| row.get(0))?;
        assert_eq!(waits_ms, 5000);
        let synchronous: i64 = index.conn.pragma_query_value(None, "synchronous", |row| row.get(0))?;
        assert_eq!(synchronous, 1, "NORMAL: it syncs at a checkpoint and not at each commit");
        Ok(())
    }

    #[test]
    fn a_search_opens_the_file_to_read_only_and_neither_makes_nor_empties_it() -> Tested {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("search.sqlite");
        assert!(matches!(SearchIndex::open_read_only(&path), Err(SearchIndexError::Missing { .. })));
        assert!(!path.exists(), "a search makes no file");

        let filling = SearchIndex::open(&path)?;
        let searching = SearchIndex::open_read_only(&path)?;
        let written = searching.conn.execute("INSERT INTO relation_seen (relation, version) VALUES ('a', x'01')", []);
        assert!(written.is_err(), "a search cannot write: {written:?}");
        let waits_ms: i64 = searching.conn.pragma_query_value(None, "busy_timeout", |row| row.get(0))?;
        assert_eq!(waits_ms, 5000, "a search waits its turn at a lock too");

        filling.conn.execute("INSERT INTO relation_seen (relation, version) VALUES ('a', x'01')", [])?;
        filling.conn.pragma_update(None, "user_version", layout::LAYOUT - 1)?;
        match SearchIndex::open_read_only(&path) {
            Err(SearchIndexError::OlderLayout { found, built, .. }) => {
                assert_eq!((found, built), (layout::LAYOUT - 1, layout::LAYOUT))
            }
            other => panic!("a search refuses an older build's layout: {:?}", other.map(|_| ())),
        }
        let kept: i64 = filling.conn.query_row("SELECT count(*) FROM relation_seen", [], |row| row.get(0))?;
        assert_eq!(kept, 1, "a search empties nothing");
        Ok(())
    }

    #[test]
    fn a_file_that_is_no_search_index_is_refused_and_left_as_it_is() -> Tested {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("store.sqlite");
        let other = Connection::open(&path)?;
        other.execute_batch("CREATE TABLE task (id TEXT PRIMARY KEY); INSERT INTO task VALUES ('a task');")?;

        assert!(matches!(SearchIndex::open(&path), Err(SearchIndexError::NotASearchIndex { .. })));
        assert!(matches!(SearchIndex::open_read_only(&path), Err(SearchIndexError::NotASearchIndex { .. })));
        let tasks: i64 = other.query_row("SELECT count(*) FROM task", [], |row| row.get(0))?;
        assert_eq!(tasks, 1);
        let mode: String = other.pragma_query_value(None, "journal_mode", |row| row.get(0))?;
        assert_eq!(mode, "delete", "not even its journal mode is changed");
        assert_eq!(std::fs::read_dir(folder.path())?.count(), 1, "and nothing is made beside it");
        Ok(())
    }

    #[test]
    fn an_empty_file_with_another_applications_mark_is_refused() -> Tested {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("others.sqlite");
        Connection::open(&path)?.pragma_update(None, "application_id", 7)?;
        assert!(matches!(SearchIndex::open(&path), Err(SearchIndexError::NotASearchIndex { .. })));
        assert!(matches!(SearchIndex::open_read_only(&path), Err(SearchIndexError::NotASearchIndex { .. })));
        Ok(())
    }

    #[test]
    fn a_file_whose_bytes_are_damaged_is_said_to_be_damaged() -> Tested {
        let folder = tempfile::tempdir()?;
        let other_bytes = folder.path().join("other-bytes.sqlite");
        std::fs::write(&other_bytes, "no database at all, ".repeat(100))?;
        assert!(matches!(SearchIndex::open(&other_bytes), Err(SearchIndexError::Damaged { .. })));
        assert!(matches!(SearchIndex::open_read_only(&other_bytes), Err(SearchIndexError::Damaged { .. })));

        let path = folder.path().join("search.sqlite");
        drop(SearchIndex::open(&path)?);
        // Its first page, which says that it is a search index, is left, and every other is not.
        let mut bytes = std::fs::read(&path)?;
        bytes[4096..].fill(0xff);
        std::fs::write(&path, bytes)?;
        let written = SearchIndex::open(&path)?.hand_in(&made_up::task("task-a", "Count the lanterns"));
        assert!(matches!(written, Err(SearchIndexError::Damaged { .. })), "{written:?}");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn a_file_in_a_folder_that_may_not_be_read_is_not_said_to_be_missing() -> Tested {
        use std::fs::{set_permissions, Permissions};
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("closed/search.sqlite");
        SearchIndex::open(&path)?;
        let closed = folder.path().join("closed");
        set_permissions(&closed, Permissions::from_mode(0o000))?;
        let opened = SearchIndex::open_read_only(&path);
        set_permissions(&closed, Permissions::from_mode(0o700))?;
        assert!(matches!(opened, Err(SearchIndexError::Open { .. })), "{:?}", opened.map(|_| ()));
        Ok(())
    }

    #[test]
    fn a_search_of_a_file_that_is_not_laid_out_yet_is_told_that_it_is_being_made() -> Tested {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("search.sqlite");
        std::fs::File::create(&path)?;
        assert!(matches!(SearchIndex::open_read_only(&path), Err(SearchIndexError::BeingMade { .. })));
        SearchIndex::open(&path)?;
        assert!(SearchIndex::open_read_only(&path).is_ok());
        Ok(())
    }
}
