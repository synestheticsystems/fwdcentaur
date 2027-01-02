//! What the database says of a store that is damaged, as an ask meets it. It is no want of room.
//!
//! The index opens no store that an earlier run left, and holds its own files open. So the store is one that the index
//! made and closed, damaged in one file, and opened here by the database's own call.

use super::*;
use crate::made_up::{a_vector, opened_in, tasks, MadeUpFolder, NUMBERS};
use crate::vector_index::question::{By, How};
use fwd_core::search_contract::modules::vector_index::FillVectorIndex;
use std::error::Error;
use std::fs;

/// Opens the store in `folder` as it stands, and compares a vector with all that it holds.
fn ask_the_store_in(folder: &Path) -> Result<Vec<u64>, Fault> {
    let shard = guarded(folder, Call::Make, || EdgeShard::load(&folder.join("store"), None))?;
    let store = Store { shard: Some(shard), folder: folder.to_owned(), has_ended: AtomicBool::new(false) };
    let whole = Question { by: By::Nothing, without: Vec::new(), how: How::ComparedWhole, at_most: 10 };
    store.nearest(&a_vector(NUMBERS, 0).expect("it has numbers"), &whole)
}

#[test]
fn an_ask_that_meets_a_store_without_the_file_of_its_vectors_is_a_failure() -> Result<(), Box<dyn Error>> {
    let folder = MadeUpFolder::new()?;
    opened_in(folder.path())?.filled.put(&tasks(0..3))?;
    assert_eq!(ask_the_store_in(folder.path())?.len(), 3);

    let parts = fs::read_dir(folder.path().join("store/segments"))?.collect::<Result<Vec<_>, _>>()?;
    let files = parts.iter().map(|part| part.path().join("vector_storage/vectors/chunk_0.mmap"));
    let removed = files.map(fs::remove_file).filter(Result::is_ok).count();
    assert_eq!(removed, 1, "one part of the store has vectors");

    let fault = ask_the_store_in(folder.path()).err().ok_or("it is not missed")?;
    assert!(fault.to_string().contains("is not readable from"), "{fault}");
    assert_eq!((fault.is_panic, fault.during), (false, Call::Ask), "{fault}");
    let error = VectorIndexError::from(fault);
    assert!(matches!(error, VectorIndexError::Failed { .. }), "{error:?}");
    Ok(())
}
