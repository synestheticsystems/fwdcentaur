//! The search index's file: opening it to fill it or to search it, and what of a file that stands at the path
//! is refused.

mod layout;

pub(super) use layout::TOKENIZER;

use super::{SearchIndex, SearchIndexError};
use crate::keeping::derived_file::{self, Found};
use rusqlite::Transaction;
use std::path::Path;
use std::time::Duration;

/// How long the connection of whoever fills the file waits at a lock another holds before it gives up. It is
/// rusqlite's own default, set here all the same so that sharing the file does not rest on a default. Whoever opens
/// the file to search it says for itself how long it waits.
const WAIT_AT_A_LOCK: Duration = Duration::from_secs(5);

impl SearchIndex {
    /// Opens the search index at `path` to fill it, making the file, the folder it is in and its
    /// tables on first use. A search index laid out by an older build is emptied and given this
    /// build's tables. One that another process has open to fill, one laid out by a newer build and
    /// a SQLite file that is no search index are refused and left as they are.
    pub fn open(path: &Path) -> Result<SearchIndex, SearchIndexError> {
        let lay_out = |tx: &Transaction<'_>, found| {
            layout::lay_out(tx, found).map_err(|source| SearchIndexError::of_sqlite(path, source))
        };
        let (conn, only_filler, ()) = derived_file::open_to_fill(path, layout::MARK, WAIT_AT_A_LOCK, lay_out)?;
        Ok(SearchIndex { conn, path: path.to_path_buf(), _only_filler: Some(only_filler) })
    }

    /// Opens the search index at `path` to read only, which is how a search opens it: it makes
    /// no search index, and it empties none, so one that is missing, being made or of another
    /// build's layout is an error that says so. SQLite itself makes two files beside the search index
    /// to read it, with `-shm` and `-wal` after its name, which stay when a search is the last to
    /// close it.
    ///
    /// `wait_at_a_lock` is how long it waits at a lock another connection holds before it gives up, now and in each
    /// read of a search. A search has somebody waiting for it, who may have waited for the file already.
    pub fn open_read_only(path: &Path, wait_at_a_lock: Duration) -> Result<SearchIndex, SearchIndexError> {
        // SQLite says of a missing file only that it could not be opened, as it says of one that may
        // not be read. So this is asked, and first: the file may be made while SQLite answers.
        if matches!(path.try_exists(), Ok(false)) {
            return Err(SearchIndexError::Missing { path: path.to_path_buf() });
        }
        let conn = derived_file::open_to_read(path, wait_at_a_lock)?;
        let index = SearchIndex { conn, path: path.to_path_buf(), _only_filler: None };
        index.refuse_to_search()?;
        Ok(index)
    }

    /// An error for a file whose content says that this build does not search it. It is looked at as a search
    /// opens the file, and again in the read that answers it: another build may have laid it out meanwhile.
    pub(super) fn refuse_to_search(&self) -> Result<(), SearchIndexError> {
        let found = self.reading(|conn| layout::MARK.found(conn))?;
        let (path, built) = (self.path.clone(), layout::LAYOUT);
        match found {
            Found::ThisLayout => Ok(()),
            // Whoever makes the file makes it empty and then lays it out.
            Found::Nothing => Err(SearchIndexError::BeingMade { path }),
            Found::OlderLayout(found) => Err(SearchIndexError::OlderLayout { path, found, built }),
            Found::NewerLayout(found) => Err(SearchIndexError::NewerLayout { path, found, built }),
            Found::AnotherKind => Err(SearchIndexError::NotASearchIndex { path }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keeping::search_index::made_up::{self, opened_to_search, Tested};
    use rusqlite::Connection;
    use std::time::Instant;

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
        assert!(matches!(opened_to_search(&path), Err(SearchIndexError::Missing { .. })));
        assert!(!path.exists(), "a search makes no file");

        let filling = SearchIndex::open(&path)?;
        let searching = opened_to_search(&path)?;
        let written = searching.conn.execute("INSERT INTO relation_seen (relation, version) VALUES ('a', x'01')", []);
        assert!(written.is_err(), "a search cannot write: {written:?}");

        filling.conn.execute("INSERT INTO relation_seen (relation, version) VALUES ('a', x'01')", [])?;
        filling.conn.pragma_update(None, "user_version", layout::LAYOUT - 1)?;
        match opened_to_search(&path) {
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
    fn a_search_gives_up_at_a_lock_after_the_wait_it_was_opened_with_and_is_told_that_it_is_a_lock() -> Tested {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("search.sqlite");
        SearchIndex::open(&path)?;
        let holds_it = Connection::open(&path)?;
        holds_it.pragma_update(None, "locking_mode", "EXCLUSIVE")?;
        holds_it.execute("INSERT INTO relation_seen (relation, version) VALUES ('a', x'01')", [])?;

        let began = Instant::now();
        let refused = SearchIndex::open_read_only(&path, Duration::from_millis(20)).map(|_| ());
        let waited = began.elapsed();
        assert!(matches!(&refused, Err(error) if error.is_a_lock() && error.may_pass()), "{refused:?}");
        assert!(waited < WAIT_AT_A_LOCK, "it waited for {waited:?}");

        drop(holds_it);
        let searching = SearchIndex::open_read_only(&path, Duration::from_millis(20))?;
        let waits_ms: i64 = searching.conn.pragma_query_value(None, "busy_timeout", |row| row.get(0))?;
        assert_eq!(waits_ms, 20, "each read of the search waits as long");
        Ok(())
    }

    #[test]
    fn a_file_that_is_no_search_index_is_refused_and_left_as_it_is() -> Tested {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("store.sqlite");
        let other = Connection::open(&path)?;
        other.execute_batch("CREATE TABLE task (id TEXT PRIMARY KEY); INSERT INTO task VALUES ('a task');")?;

        assert!(matches!(SearchIndex::open(&path), Err(SearchIndexError::NotASearchIndex { .. })));
        assert!(matches!(opened_to_search(&path), Err(SearchIndexError::NotASearchIndex { .. })));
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
        assert!(matches!(opened_to_search(&path), Err(SearchIndexError::NotASearchIndex { .. })));
        Ok(())
    }

    #[test]
    fn a_file_whose_bytes_are_damaged_is_said_to_be_damaged() -> Tested {
        let folder = tempfile::tempdir()?;
        let other_bytes = folder.path().join("other-bytes.sqlite");
        std::fs::write(&other_bytes, "no database at all, ".repeat(100))?;
        assert!(matches!(SearchIndex::open(&other_bytes), Err(SearchIndexError::Damaged { .. })));
        assert!(matches!(opened_to_search(&other_bytes), Err(SearchIndexError::Damaged { .. })));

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
        let opened = opened_to_search(&path);
        set_permissions(&closed, Permissions::from_mode(0o700))?;
        assert!(matches!(opened, Err(SearchIndexError::Open { .. })), "{:?}", opened.map(|_| ()));
        Ok(())
    }

    #[test]
    fn a_search_of_a_file_that_is_not_laid_out_yet_is_told_that_it_is_being_made() -> Tested {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("search.sqlite");
        std::fs::File::create(&path)?;
        assert!(matches!(opened_to_search(&path), Err(SearchIndexError::BeingMade { .. })));
        SearchIndex::open(&path)?;
        assert!(opened_to_search(&path).is_ok());
        Ok(())
    }

    /// A copy of the files as they are while the tables are written and not committed is what a kill at that moment
    /// leaves. The file is in WAL mode by then.
    #[test]
    fn a_search_of_a_file_whose_making_was_cut_off_is_told_that_it_is_being_made() -> Tested {
        let (making, left) = (tempfile::tempdir()?, tempfile::tempdir()?);
        let copied = || -> std::io::Result<()> {
            for file in std::fs::read_dir(making.path())? {
                let file = file?;
                std::fs::copy(file.path(), left.path().join(file.file_name()))?;
            }
            Ok(())
        };
        let made = making.path().join("search.sqlite");
        let (_, _, copied) = derived_file::open_to_fill(&made, layout::MARK, WAIT_AT_A_LOCK, |tx, found| {
            let laid_out = layout::lay_out(tx, found).and_then(|()| tx.cache_flush());
            laid_out.map_err(|source| SearchIndexError::of_sqlite(&made, source))?;
            Ok::<_, SearchIndexError>(copied())
        })?;
        copied?;
        let mut files: Vec<_> =
            std::fs::read_dir(left.path())?.map(|file| Ok(file?.file_name())).collect::<std::io::Result<_>>()?;
        files.sort();
        assert_eq!(files, ["search.sqlite", "search.sqlite-shm", "search.sqlite-wal", "search.sqlite.lock"]);

        let path = left.path().join("search.sqlite");
        let refused = opened_to_search(&path).map(|_| ());
        assert!(matches!(refused, Err(SearchIndexError::BeingMade { .. })), "{refused:?}");
        SearchIndex::open(&path)?;
        assert!(opened_to_search(&path).is_ok());
        Ok(())
    }

    /// An older build laid the tables out before it had the file go over to WAL mode. So what a kill left of its making
    /// is a file with a rollback journal.
    #[test]
    fn a_search_of_a_file_that_an_older_build_was_cut_off_making_is_told_that_it_is_being_made() -> Tested {
        let folder = tempfile::tempdir()?;
        let (made, path) = (folder.path().join("made.sqlite"), folder.path().join("search.sqlite"));
        let mut conn = Connection::open(&made)?;
        let tx = conn.transaction()?;
        layout::lay_out(&tx, Found::Nothing)?;
        tx.cache_flush()?;
        std::fs::copy(&made, &path)?;
        std::fs::copy(folder.path().join("made.sqlite-journal"), folder.path().join("search.sqlite-journal"))?;

        let refused = opened_to_search(&path).map(|_| ());
        assert!(matches!(refused, Err(SearchIndexError::BeingMade { .. })), "{refused:?}");
        SearchIndex::open(&path)?;
        assert!(opened_to_search(&path).is_ok());
        Ok(())
    }

    #[test]
    fn an_opening_that_fails_has_not_emptied_a_file_of_an_older_layout() -> Tested {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("search.sqlite");
        SearchIndex::open(&path)?.hand_in(&made_up::task("task-a", "Count the lanterns"))?;
        let conn = Connection::open(&path)?;
        conn.pragma_update(None, "user_version", layout::LAYOUT - 1)?;
        let mode: String = conn.pragma_update_and_check(None, "journal_mode", "DELETE", |row| row.get(0))?;
        assert_eq!(mode, "delete");
        drop(conn);
        // A folder where SQLite makes the file that WAL mode needs.
        let in_the_way = folder.path().join("search.sqlite-shm");
        std::fs::create_dir(&in_the_way)?;
        let failed = SearchIndex::open(&path).map(|_| ());
        std::fs::remove_dir(in_the_way)?;

        let conn = Connection::open(&path)?;
        let records: i64 = conn.query_row("SELECT count(*) FROM record", [], |row| row.get(0))?;
        let layout: i32 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
        assert_eq!((records, layout), (1, layout::LAYOUT - 1), "{failed:?}");
        assert!(matches!(failed, Err(SearchIndexError::Sqlite { .. })), "{failed:?}");
        Ok(())
    }

    #[test]
    fn a_second_filler_is_refused_until_the_first_is_done_and_a_search_is_not() -> Tested {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("search.sqlite");
        let mut first = SearchIndex::open(&path)?;
        first.hand_in(&made_up::task("task-a", "Count the lanterns"))?;

        assert!(matches!(SearchIndex::open(&path), Err(SearchIndexError::BeingFilled { .. })));
        assert_eq!(made_up::holding(&opened_to_search(&path)?, "lanterns")?, ["task-a"]);
        first.hand_in(&made_up::task("task-b", "Trim the lanterns"))?;

        drop(first);
        assert_eq!(made_up::holding(&SearchIndex::open(&path)?, "lanterns")?, ["task-a", "task-b"]);
        Ok(())
    }

    #[test]
    fn a_build_that_would_empty_the_file_is_refused_before_it_does_while_an_older_build_fills_it() -> Tested {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("search.sqlite");
        let mut older = SearchIndex::open(&path)?;
        older.hand_in(&made_up::task("task-a", "Count the lanterns"))?;
        older.conn.pragma_update(None, "user_version", layout::LAYOUT - 1)?;

        assert!(matches!(SearchIndex::open(&path), Err(SearchIndexError::BeingFilled { .. })));
        assert_eq!(made_up::holding(&older, "lanterns")?, ["task-a"]);
        Ok(())
    }
}
