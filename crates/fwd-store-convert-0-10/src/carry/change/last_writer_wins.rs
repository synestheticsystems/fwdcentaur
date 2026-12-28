//! A last-writer-wins change, written by the engine's own writer.

use std::collections::BTreeMap;

use ankurah::core::error::MutationError;
use ankurah::core::property::backend::{LWWBackend, PropertyBackend};
use ankurah::proto::BackendOperation;
use ankurah::{PropertyId, Value};

use crate::carry::c8df01cc::shapes::{LwwDiff, LWW_DIFF_VERSION};

#[derive(Debug, thiserror::Error)]
pub enum WriteError {
    #[error("Ankurah's own writer failed: {0}")]
    Engine(Box<MutationError>),
    #[error("Ankurah's own writer gave {0} changes for one")]
    NotOne(usize),
    #[error("Ankurah's own writer wraps a last-writer-wins change otherwise than the old changes were read")]
    OtherWrapper,
}

/// The change that sets each property of `entries` to its value; none clears it.
pub fn last_writer_wins(entries: &BTreeMap<PropertyId, Option<Value>>) -> Result<BackendOperation, WriteError> {
    let backend = LWWBackend::new();
    for (property, value) in entries {
        backend.set(*property, value.clone());
    }
    let mut written = backend.to_operations().map_err(|error| WriteError::Engine(Box::new(error)))?.unwrap_or_default();
    if written.len() != 1 {
        return Err(WriteError::NotOne(written.len()));
    }
    let written = written.remove(0);
    require_known_wrapper(&written, entries)?;
    Ok(written)
}

/// What [`last_writer_wins`] wrote, read back.
pub fn entries_of(written: &BackendOperation) -> BTreeMap<PropertyId, Option<Value>> {
    let decode = |bytes| bincode::deserialize::<LwwDiff>(bytes).and_then(|change| bincode::deserialize(&change.data));
    decode(&written.diff).expect("a change in the wrapper that each is held to as it is written")
}

/// Ankurah keeps the wrapper of such a change to itself and promises nothing of it. The old changes were
/// read through a copy of it made by hand, so the two must agree, or that reading is not to be trusted.
fn require_known_wrapper(
    written: &BackendOperation,
    entries: &BTreeMap<PropertyId, Option<Value>>,
) -> Result<(), WriteError> {
    let bytes = |shape| bincode::serialize(shape).expect("a map of values encodes");
    let copy = LwwDiff { version: LWW_DIFF_VERSION, data: bytes(entries) };
    if written.diff == bincode::serialize(&copy).expect("a wrapper encodes") {
        Ok(())
    } else {
        Err(WriteError::OtherWrapper)
    }
}

#[cfg(test)]
mod tests {
    use ankurah::EntityId;

    use super::*;

    fn entries() -> BTreeMap<PropertyId, Option<Value>> {
        let property = |byte| PropertyId::EntityId(EntityId::from_bytes([byte; 32]));
        [(property(2), Some(Value::I64(4))), (property(1), None)].into()
    }

    #[test]
    fn a_change_sets_and_clears_what_it_is_given() {
        let change = last_writer_wins(&entries()).unwrap();
        assert_eq!(entries_of(&change), entries());
    }

    #[test]
    fn a_change_of_nothing_is_refused() {
        assert!(matches!(last_writer_wins(&BTreeMap::new()), Err(WriteError::NotOne(0))));
    }

    #[test]
    fn a_change_in_another_wrapper_than_the_one_old_changes_are_read_through_is_refused() {
        let mut change = last_writer_wins(&entries()).unwrap();
        assert!(require_known_wrapper(&change, &entries()).is_ok());
        change.diff[0] += 1;
        assert!(matches!(require_known_wrapper(&change, &entries()), Err(WriteError::OtherWrapper)));
    }
}
