//! Opening a vector index, which is no call of the contract, since where one is kept is its module's to say.

use crate::asking::AskedIndex;
use crate::filling::FilledIndex;
use crate::folder::Folder;
use crate::store::Store;
use crate::vector_index::VectorIndex;
use fwd_core::search_contract::modules::embedder::Fingerprint;
use std::path::Path;
use std::sync::Arc;

mod error;

pub use error::{OpeningError, WhoseDoing};

#[cfg(test)]
mod tests;

/// An open vector index: a handle to fill it and one to ask it. The index is closed when both are dropped, and its
/// folder can be opened again only then.
pub struct Opened {
    pub filled: FilledIndex,
    pub asked: AskedIndex,
}

/// Opens `folder` to hold the vectors of `holds`, and empties it first. What an index holds is never kept from one opening
/// to the next, by any build, so whoever opens it fills it again.
///
/// A folder that is not there is made. One that has this module's mark is emptied of everything, also where the mark does
/// not read and also where a newer build laid the folder out. One that holds something and has no mark is refused and left
/// as it is, and so is one that is open already, in this process or in another. After an error of the system or of the
/// database the folder is this module's as it was before, with all it held or emptied, and can be opened again.
pub fn open_anew(folder: &Path, holds: &Fingerprint) -> Result<Opened, OpeningError> {
    let folder = Folder::emptied(folder)?;
    let store = Store::make(folder.path(), &folder.of_the_store(), holds.numbers)?;
    let index = Arc::new(VectorIndex::new(store, holds.clone(), folder));
    Ok(Opened { filled: FilledIndex::of(Arc::clone(&index)), asked: AskedIndex::of(index) })
}
