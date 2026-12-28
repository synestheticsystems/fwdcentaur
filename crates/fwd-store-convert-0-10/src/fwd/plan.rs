//! The plan by which a store of fwd's is carried: everything that the carrying must know of fwd and of the
//! Commons, by the ids that this one store has for it.

mod anchor_key;
mod moves;
pub mod not_carried;

use std::collections::{HashMap, HashSet};

use self::anchor_key::ANCHOR_KEY;
use self::not_carried::NotCarried;
use super::commons::Minted;
use super::former::kinds::Kind;
use super::former::own::Own;
use crate::carry::c8df01cc::shapes::{Id32, Value};
use crate::carry::c8df01cc::survey::Survey;
use crate::carry::translation::plan::{HoldsIds, Plan};

pub use moves::moved_and_not_defined;

/// The plan for `survey`, whose records of `not_carried` stay behind.
///
/// # Panics
/// Where `minted` has no line for the component `cognition.intention`, or for its property `title` or `description`.
pub fn plan(survey: &Survey, own: &Own, minted: &Minted, not_carried: &NotCarried) -> Plan {
    let mut holds_ids = HashMap::new();
    if let Some(serves) = own.property(Kind::Principal.component(), "serves") {
        holds_ids.insert(serves, HoldsIds::JsonAsText);
    }
    if let Some(key) = own.property(Kind::CodeAnchor.component(), ANCHOR_KEY) {
        holds_ids.insert(key, HoldsIds::WorkedOut(anchor_key::made_again(own)));
    }
    Plan {
        not_carried: not_carried.records().map(|(record, reason)| (*record, reason.words())).collect(),
        mapped: minted.in_place().map(|(line, new)| (line.old, new)).collect(),
        moved: moves::moved(own, minted),
        brings: moves::brings(own, minted),
        comes_with: moves::comes_with(own),
        holds_ids,
        absent: absent(survey),
    }
}

/// The ids that references name, in any event, and that are no record of the store.
fn absent(survey: &Survey) -> HashSet<Id32> {
    let writes = survey.records.iter().flat_map(|record| &record.writes);
    let named = writes.filter_map(|write| match write.value {
        Some(Value::EntityId(id)) => Some(id),
        _ => None,
    });
    named.filter(|id| !survey.index.contains_key(id)).collect()
}

#[cfg(test)]
mod tests;
