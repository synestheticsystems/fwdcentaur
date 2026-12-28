//! What a reader is told of memories that are there and cannot be read: which they are, and, where one
//! of a memory's relations is why, which that is.

use crate::model::RelationView;
use ankurah::property::PropertyAccessError;
use ankurah::EntityId;
use std::collections::BTreeMap;

/// The memories a read could not read, by id, each with the relation of it that does not read, where
/// that is why; none where the memory itself does not. A relation that does not say which memory it is of
/// stands under its own id.
pub type Unreadable = BTreeMap<EntityId, Option<RelationNotRead>>;

/// An attachment or a touch that does not read, so that what it says of its memory is not known: why a
/// read of one memory or an act on it is refused, and, for an attachment, why a list counts the memory as
/// [`Unreadable`].
#[derive(Debug, thiserror::Error)]
pub enum RelationNotRead {
    #[error("the memory {memory} cannot be read, since its relation {relation} cannot be")]
    Of { memory: EntityId, relation: EntityId, source: Box<PropertyAccessError> },
    #[error("the relation {relation} does not say which memory it is of")]
    OfNoMemory { relation: EntityId, source: Box<PropertyAccessError> },
}

impl RelationNotRead {
    /// That `relation`, an attachment or a touch, does not read, as `source` says.
    pub(super) fn new(relation: &RelationView, source: PropertyAccessError) -> RelationNotRead {
        let (relation, source) = ((relation.id(), relation.from_id()), Box::new(source));
        match relation {
            (relation, Ok(memory)) => RelationNotRead::Of { memory, relation, source },
            (relation, Err(_)) => RelationNotRead::OfNoMemory { relation, source },
        }
    }

    /// The id a list counts it by.
    fn counted_by(&self) -> EntityId {
        match self {
            RelationNotRead::Of { memory, .. } => *memory,
            RelationNotRead::OfNoMemory { relation, .. } => *relation,
        }
    }
}

/// Counts the memory of the relation `why` tells of in `unreadable`, once however many of its relations
/// do not read.
pub(super) fn count(unreadable: &mut Unreadable, why: RelationNotRead) {
    unreadable.entry(why.counted_by()).or_insert(Some(why));
}
