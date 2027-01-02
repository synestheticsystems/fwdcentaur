//! A project's records of one kind, or its relations of one kind, however many there are, in reads that
//! each find a bounded number. The store's engine binds one value for each record a read finds, and SQLite
//! binds 32,766 at most in one statement (`super`, [`super::IDS_PER_READ`]), so one read of them all fails
//! whole once a project holds more than that. A read here selects a range of ids beside the project, and
//! beside a relation's kind, which every relation has, and is limited; one that comes back full may have
//! left some out, so its range is read again as its two halves.

#[cfg(feature = "native")]
use super::held::KnownHeld;
use super::selections::equals;
use super::{ProjectGraph, RecordViews};
use crate::model::{RelationKind, RelationView};
use crate::query::comparing;
use ankurah::ankql::ast::{ComparisonOperator, Parsed, Predicate, Selection};
use ankurah::error::RetrievalError;
use ankurah::{EntityId, Value};

/// The most records one read of [`ProjectGraph::all_in_parts`] or [`ProjectGraph::relations_of_kind`]
/// finds: more than one, so that a range of one id is never full.
pub const RECORDS_PER_READ: usize = 1_000;

/// The ids whose first `shared` bits are those of `first`, whose other bits are zeros.
struct Ids {
    first: [u8; EntityId::BYTE_LEN],
    shared: usize,
}

/// The byte of an id that holds the bit `bit`, counted from the id's start, and that bit in it.
fn bit_at(bit: usize) -> (usize, u8) {
    (bit / 8, 0x80 >> (bit % 8))
}

impl Ids {
    /// Every id there can be.
    fn every() -> Ids {
        Ids { first: [0; EntityId::BYTE_LEN], shared: 0 }
    }

    fn last(&self) -> [u8; EntityId::BYTE_LEN] {
        let mut last = self.first;
        for (byte, mask) in (self.shared..EntityId::BYTE_LEN * 8).map(bit_at) {
            last[byte] |= mask;
        }
        last
    }

    /// Those whose next bit is zero, and those whose next bit is one.
    fn halves(self) -> [Ids; 2] {
        let (byte, mask) = bit_at(self.shared);
        let mut upper = self.first;
        upper[byte] |= mask;
        [self.first, upper].map(|first| Ids { first, shared: self.shared + 1 })
    }

    fn selected(&self) -> Predicate<Parsed> {
        let bound = |operator, id| Box::new(comparing("id", operator, Value::Ref(EntityId::from_bytes(id))));
        Predicate::And(
            bound(ComparisonOperator::GreaterThanOrEqual, self.first),
            bound(ComparisonOperator::LessThanOrEqual, self.last()),
        )
    }
}

impl ProjectGraph {
    /// Every record of the project's read as `R`, as [`ProjectGraph::all`] reads them, each once and in no
    /// order, in reads that each find [`RECORDS_PER_READ`] at most: one read where there are fewer.
    pub async fn all_in_parts<R: RecordViews>(&self) -> Result<Vec<R>, RetrievalError> {
        self.in_parts(Predicate::True).await
    }

    /// What [`ProjectGraph::all_in_parts`] reads, for a reader of a kind that the node may hold no record of,
    /// in any project: nothing then, by one small read that names no property, where a read by the project
    /// would load the whole store (`held`).
    #[cfg(feature = "native")]
    pub(crate) async fn all_in_parts_if_any<R: RecordViews>(&self) -> Result<Vec<R>, RetrievalError> {
        if !KnownHeld::default().ask::<R::Select>(&self.ctx).await? {
            return Ok(Vec::new());
        }
        self.all_in_parts().await
    }

    /// Every relation of `kind` that the project made, whatever its status, each once and in no order, in
    /// reads that each find [`RECORDS_PER_READ`] at most: one read where there are fewer.
    pub async fn relations_of_kind(&self, kind: RelationKind) -> Result<Vec<RelationView>, RetrievalError> {
        self.in_parts(equals("kind", Value::String(kind.to_string()))).await
    }

    /// The project's records that `selected` selects, a range of ids at a time.
    async fn in_parts<R: RecordViews>(&self, selected: Predicate<Parsed>) -> Result<Vec<R>, RetrievalError> {
        let mut found = Vec::new();
        let mut ranges = vec![Ids::every()];
        while let Some(ids) = ranges.pop() {
            let part = Selection {
                predicate: Predicate::And(Box::new(selected.clone()), Box::new(ids.selected())),
                order_by: None,
                limit: Some(RECORDS_PER_READ as u64),
            };
            let part: Vec<R> = self.fetch(part).await?;
            if part.len() < RECORDS_PER_READ {
                found.extend(part);
            } else {
                ranges.extend(ids.halves());
            }
        }
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::Ids;
    use ankurah::EntityId;

    /// Each id is in one of the two halves of a range alone, down to a range of one id.
    #[test]
    fn the_halves_of_a_range_of_ids_hold_each_of_its_ids_once() {
        let id = std::array::from_fn(|byte| (byte * 37) as u8);
        let holds = |ids: &Ids| ids.first <= id && id <= ids.last();
        let mut ids = Ids::every();
        assert_eq!((ids.first, ids.last()), ([0; EntityId::BYTE_LEN], [0xff; EntityId::BYTE_LEN]));
        while ids.first != ids.last() {
            let (first, last) = (ids.first, ids.last());
            let [lower, upper] = ids.halves();
            assert_eq!((lower.first, upper.last()), (first, last));
            assert!(lower.last() < upper.first);
            assert_ne!(holds(&lower), holds(&upper));
            ids = if holds(&lower) { lower } else { upper };
        }
        assert_eq!(ids.first, id);
    }
}
