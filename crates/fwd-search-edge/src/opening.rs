//! Opening a vector index, which is no call of the contract, since where one is kept is its module's to say.

use crate::asking::AskedIndex;
use crate::filling::FilledIndex;
use crate::folder::{Folder, OpeningError};
use crate::store::Store;
use crate::vector_index::VectorIndex;
use fwd_core::search_contract::modules::embedder::Fingerprint;
use std::path::Path;
use std::sync::Arc;

#[cfg(test)]
mod tests;

/// An open vector index: a handle to fill it and one to ask it. The index is closed when both are dropped, and its
/// folder can be opened again only then.
pub struct Opened {
    pub filled: FilledIndex,
    pub asked: AskedIndex,
}

/// Opens `folder` to hold the vectors of `holds`, and empties it first of whatever this module kept there.
///
/// A folder that is not there is made. One that holds anything else, or that a newer build laid out, is refused and
/// left as it is, and so is one that is open already, in this process or in another.
pub fn open_anew(folder: &Path, holds: &Fingerprint) -> Result<Opened, OpeningError> {
    let folder = Folder::emptied_for(folder, holds)?;
    let store = Store::make(folder.path(), &folder.of_the_store(), holds.numbers)
        .map_err(|fault| OpeningError::Failed { what: fault.what(), cause: fault.into() })?;
    let index = Arc::new(VectorIndex::new(store, holds.clone(), folder));
    Ok(Opened { filled: FilledIndex::of(Arc::clone(&index)), asked: AskedIndex::of(index) })
}
