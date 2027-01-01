//! Reads of what many records a reader holds have between them, by those records' ids, whichever project each is
//! in. Each takes [`IDS_PER_READ`] of the ids at a time, so that it does not fail for how many the reader
//! holds; for no ids it reads nothing.

use super::selections::{among, relations_at_any};
use super::{ProjectGraph, RecordViews, IDS_PER_READ};
use crate::model::{Relation, RelationKind, RelationView};
use crate::query::selecting;
use ankurah::error::RetrievalError;
use ankurah::EntityId;
use std::collections::BTreeSet;

/// `ids`, [`IDS_PER_READ`] at a time.
pub(super) fn parts(ids: &BTreeSet<EntityId>) -> Vec<BTreeSet<EntityId>> {
    let ids: Vec<EntityId> = ids.iter().copied().collect();
    ids.chunks(IDS_PER_READ).map(|part| part.iter().copied().collect()).collect()
}

impl ProjectGraph {
    /// The relations of `kind` to any of the records `ids`, whichever project made them, in no order.
    pub async fn relations_to_any(
        &self,
        ids: &BTreeSet<EntityId>,
        kind: RelationKind,
    ) -> Result<Vec<RelationView>, RetrievalError> {
        self.relations_with_any("to_id", ids, kind).await
    }

    /// The relations of `kind` from any of the records `ids`, whichever project made them, in no order.
    pub(crate) async fn relations_from_any(
        &self,
        ids: &BTreeSet<EntityId>,
        kind: RelationKind,
    ) -> Result<Vec<RelationView>, RetrievalError> {
        self.relations_with_any("from_id", ids, kind).await
    }

    async fn relations_with_any(
        &self,
        end: &str,
        ids: &BTreeSet<EntityId>,
        kind: RelationKind,
    ) -> Result<Vec<RelationView>, RetrievalError> {
        let mut relations = Vec::new();
        for part in parts(ids) {
            relations.extend(self.ctx.fetch::<Relation>(relations_at_any(end, &part, kind)).await?);
        }
        Ok(relations)
    }

    /// The records among `ids` that the node holds as `R`, whichever project each is in, in no order. One it
    /// holds as something else, or does not hold, is left out, so that a reader of ids of several kinds reads
    /// them once for each kind it knows.
    pub(crate) async fn records_with_ids<R: RecordViews>(
        &self,
        ids: &BTreeSet<EntityId>,
    ) -> Result<Vec<R>, RetrievalError> {
        let mut records = Vec::new();
        for part in parts(ids) {
            records.extend(self.ctx.fetch::<R::Select>(selecting(among("id", &part))).await?);
        }
        Ok(records)
    }
}
