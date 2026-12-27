//! Ids that name no record, to fill a read of many records with.

use ankurah::EntityId;

/// `count` ids that name no record, each before any record's in the order of ids, whose first bytes are
/// never all zero.
pub fn nobodys(count: usize) -> impl Iterator<Item = EntityId> {
    (0..count).map(|n| {
        let mut bytes = [0; 32];
        bytes[24..].copy_from_slice(&(n as u64).to_be_bytes());
        EntityId::from_bytes(bytes)
    })
}
