//! Which daemon keeps the search index, as the file itself names it.
//!
//! The folder that holds the file and the one by which a command finds the running daemon are set apart from
//! each other. So a command can join one daemon and open the file that another one keeps, or has kept, and it
//! would then find words of records that it cannot read. By this row it sees whose file it has.

use super::SearchIndex;
use crate::SearchIndexError;

/// The daemon that keeps a search index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keeper {
    /// The id it made for itself as it started (`fwd_core::daemon::PortFile::instance_id`), so that one which
    /// was started again is another keeper.
    pub instance_id: String,
}

impl SearchIndex {
    /// Writes that `keeper` keeps the file, in place of whoever did before. It is an error on one that was
    /// opened to read only.
    pub fn name_keeper(&mut self, keeper: &Keeper) -> Result<(), SearchIndexError> {
        self.writing(|tx| tx.execute("UPDATE keeper SET instance_id = ?1", [&keeper.instance_id]).map(|_| ()))
    }

    /// The daemon that keeps the file, and none until one has said that it does.
    pub fn keeper(&self) -> Result<Option<Keeper>, SearchIndexError> {
        let instance_id: Option<String> =
            self.reading(|conn| conn.query_row("SELECT instance_id FROM keeper", [], |row| row.get(0)))?;
        Ok(instance_id.map(|instance_id| Keeper { instance_id }))
    }

    /// Refuses a search that goes by `keeper` where the file is another's, and where this build does not read
    /// its layout, which is looked at first: one of another layout may have no such row. A file that no daemon
    /// has named itself in is still being made.
    ///
    /// Whoever fills the file may have been replaced since a search opened it, so each search asks this at the
    /// beginning of the one read that it answers from.
    pub(crate) fn refuse_unless_kept_by(&self, keeper: &Keeper) -> Result<(), SearchIndexError> {
        self.reading_one_state(|| {
            self.refuse_to_search()?;
            let path = self.path.clone();
            match self.keeper()? {
                Some(found) if found == *keeper => Ok(()),
                Some(found) => Err(SearchIndexError::KeptByAnother { path, keeper: found }),
                None => Err(SearchIndexError::BeingMade { path }),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search_index::made_up::Tested;

    fn daemon(instance_id: &str) -> Keeper {
        Keeper { instance_id: instance_id.to_owned() }
    }

    #[test]
    fn a_keeper_that_is_written_is_read_again_and_a_second_takes_its_place() -> Tested {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("search.sqlite");
        let mut index = SearchIndex::open(&path)?;
        let searching = SearchIndex::open_read_only(&path)?;
        assert_eq!([index.keeper()?, searching.keeper()?], [None, None], "a new file has none");
        for keeper in [daemon("daemon-a"), daemon("daemon-b")] {
            index.name_keeper(&keeper)?;
            assert_eq!([index.keeper()?, searching.keeper()?], [Some(keeper.clone()), Some(keeper)]);
        }
        drop(index);
        assert_eq!(SearchIndex::open(&path)?.keeper()?, Some(daemon("daemon-b")), "it stands until another is named");
        Ok(())
    }

    #[test]
    fn a_search_can_not_name_a_keeper() -> Tested {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("search.sqlite");
        SearchIndex::open(&path)?.name_keeper(&daemon("daemon-a"))?;
        let mut searching = SearchIndex::open_read_only(&path)?;
        let named = searching.name_keeper(&daemon("daemon-b"));
        assert!(matches!(named, Err(SearchIndexError::Sqlite { .. })), "{named:?}");
        assert_eq!(searching.keeper()?, Some(daemon("daemon-a")));
        Ok(())
    }
}
