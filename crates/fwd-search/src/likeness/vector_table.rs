//! The table of vectors: one plain SQLite file that keeps every vector, at a path its caller gives.
//!
//! Making the vectors is dear, and an index of them can be lost. So each is kept here, beside the hash of the
//! text it was made from, and this table says which records have one. It holds no text. Whatever finds the
//! nearest can be filled from it again with no call to a model.
//!
//! Everything in it can be made again from the store, but only by giving a model every record once more. So an
//! opening throws sound vectors away in one case alone: a build that has a later model empties those of an earlier
//! one, which cannot be compared with its own. One that holds a later model's is left as it is, and a build that has
//! no model takes the file for whatever it holds (`file/made_by.rs`). A file of an older layout is carried over with
//! all it holds. A row that cannot be read is dropped as damaged, so rows that an older build could not read, as those
//! of a kind of record that it does not know, come with a newer layout, which that build leaves alone
//! (`file/layout.rs`).
//!
//! A table whose file does not open is a table all the same, and a closed one: whoever keeps the words of the
//! records level keeps on doing so whatever becomes of the vectors. One process fills a table at a time.
//!
//! It is filled as every vector index is (`filled.rs`), and searches ask it by a handle of their own (`asked.rs`).
//! It gives the vector of a record. The nearest it does not find: that is for an index, which it holds behind it,
//! or none (`behind.rs`). It brings an index level with itself before one is put there (`behind/level.rs`).

mod asked;
mod behind;
mod error;
mod file;
mod filled;
#[cfg(test)]
pub(crate) mod made_up;

pub use asked::AsksTheTable;
use asked::FileToAsk;
pub use behind::{IndexFailure, Levelled};
pub use error::VectorTableError;
pub use file::made_by::{ModelInOrder, OpenedBy};
use file::OpenFile;
use fwd_core::search_contract::modules::embedder::Fingerprint;
use fwd_core::search_contract::modules::vector_index::{FillVectorIndex, VectorIndexError};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The table of vectors at a path, open to be filled or closed.
pub struct VectorTable {
    path: PathBuf,
    model: ModelInOrder,
    by: OpenedBy,
    asks: AsksTheTable,
    /// The index behind the table, as it is filled.
    index: Option<Box<dyn FillVectorIndex + Send>>,
    /// The open file, or why the table is closed.
    file: Result<OpenFile, Arc<VectorTableError>>,
}

/// What an opening did that its caller tells of.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Opening {
    /// The earlier model whose vectors were emptied.
    pub emptied_of: Option<Fingerprint>,
    /// How many rows were damaged and are gone. Their records wait for the model again.
    pub rows_dropped: usize,
}

impl VectorTable {
    /// Opens the table at `path` to fill it, making the file and the folder it is in on first use, and always
    /// gives a table: one whose file does not open is closed ([`Self::opening`] says why), and its file is as it
    /// was. `model` is the one whose vectors this build goes by, whether or not it can make them.
    pub fn open(path: &Path, model: &ModelInOrder, by: OpenedBy) -> VectorTable {
        let (file, asked) = open_both_ways(path, model, by);
        let (path, asks) = (path.to_path_buf(), AsksTheTable::of(asked));
        VectorTable { path, model: model.clone(), by, asks, index: None, file }
    }

    /// What the opening did, or why the table is closed.
    pub fn opening(&self) -> Result<&Opening, &VectorTableError> {
        self.file.as_ref().map(|file| &file.opening).map_err(|why| &**why)
    }

    /// Closes the table after an error of its own, `because`, lets the index behind it go, and lets another process
    /// have the file. One that is closed already stays so for the reason it has.
    pub fn close(&mut self, because: VectorIndexError) {
        if self.file.is_ok() {
            let why = VectorTableError::FailedWhileOpen { path: self.path.clone(), source: because };
            self.stands_as(closed(why));
        }
    }

    /// Tries a closed table again, at the same path and for the same model. One that is open stays as it is.
    pub fn open_again(&mut self) -> Result<(), &VectorTableError> {
        if self.file.is_err() {
            self.stands_as(open_both_ways(&self.path, &self.model, self.by));
        }
        self.opening().map(|_| ())
    }

    /// What any number of searches ask, from any thread. It stays good when the table is closed and opened again, and
    /// for as long as there is this table.
    pub fn asks(&self) -> AsksTheTable {
        self.asks.clone()
    }

    fn stands_as(&mut self, (file, asked): (Result<OpenFile, Arc<VectorTableError>>, FileToAsk)) {
        // The handles close the file first. The last to close a file in WAL mode brings the log into it, which a
        // connection that only reads cannot do.
        self.asks.now_find(asked);
        self.index = None;
        self.file = file;
    }
}

/// Its handles may be left, and find nothing more: neither the file nor the index.
impl Drop for VectorTable {
    fn drop(&mut self) {
        let why = VectorTableError::NoLongerKept { path: self.path.clone() };
        self.stands_as(closed(why));
    }
}

/// Opens the file to be filled and to be asked. The table is closed to both when one of the two fails.
fn open_both_ways(
    path: &Path,
    model: &ModelInOrder,
    by: OpenedBy,
) -> (Result<OpenFile, Arc<VectorTableError>>, FileToAsk) {
    let opened = file::open(path, model, by).and_then(|file| Ok((file, file::open_to_read(path)?)));
    match opened {
        Ok((file, conn)) => (Ok(file), FileToAsk::Open { conn, path: path.to_path_buf() }),
        Err(why) => closed(why),
    }
}

/// A table that is closed to both, for one reason.
fn closed(why: VectorTableError) -> (Result<OpenFile, Arc<VectorTableError>>, FileToAsk) {
    let why = Arc::new(why);
    (Err(Arc::clone(&why)), FileToAsk::Closed(why))
}

#[cfg(test)]
mod tests {
    use super::made_up::{model, ScratchTable};
    use super::*;
    use crate::keeping::search_index::made_up::Tested;

    #[test]
    fn a_table_that_does_not_open_is_closed_and_opens_once_what_kept_it_is_gone() -> Tested {
        let scratch = ScratchTable::new()?;
        let first = scratch.open(&model("counts", 1));
        let mut second = scratch.open(&model("counts", 1));
        for _ in 0..2 {
            let refused = second.open_again().map_err(|why| why.to_string());
            assert_eq!(refused, second.opening().map(|_| ()).map_err(|why| why.to_string()));
            assert!(matches!(second.opening(), Err(VectorTableError::BeingFilled { .. })), "{refused:?}");
        }
        drop(first);
        assert!(second.opening().is_err(), "it does not open by itself");
        second.open_again().map_err(|why| why.to_string())?;
        assert_eq!(second.opening().map_err(|why| why.to_string())?, &Opening::default());
        Ok(())
    }

    #[test]
    fn a_table_that_is_closed_lets_the_file_go_and_keeps_the_first_reason() -> Tested {
        let scratch = ScratchTable::new()?;
        let mut table = scratch.open(&model("counts", 1));
        table.close(VectorIndexError::failed("the disk is gone", "gone"));
        table.close(VectorIndexError::failed("another reason", "another"));
        match table.opening() {
            Err(why @ VectorTableError::FailedWhileOpen { .. }) => {
                let why = why.to_string();
                assert!(why.contains("the disk is gone"), "{why}");
            }
            other => panic!("it was closed after an error: {other:?}"),
        }
        let another = scratch.open(&model("counts", 1));
        assert!(another.opening().is_ok(), "another may fill the file now");
        drop(another);
        table.open_again().map_err(|why| why.to_string())?;
        assert!(table.opening().is_ok());
        Ok(())
    }
}
