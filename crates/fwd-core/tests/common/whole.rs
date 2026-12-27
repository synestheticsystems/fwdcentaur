//! An intention read whole, and which of them a live query holds: what the suites on a record of
//! several components share (record.rs, intention_reads.rs).

use ankurah::signals::Peek;
use ankurah::{EntityId, LiveQuery};
use fwd_core::intentions::IntentionParts;
use fwd_core::model::PlacementView;
use std::collections::BTreeSet;

/// An intention as a read takes it whole: its placement beside the views every intention carries.
pub type Whole = (PlacementView, IntentionParts);

/// The ids of the records `query` holds now, each held through every view the read names.
pub fn held(query: &LiveQuery<Whole>) -> BTreeSet<EntityId> {
    query.peek().iter().map(|(placement, _)| placement.id()).collect()
}
