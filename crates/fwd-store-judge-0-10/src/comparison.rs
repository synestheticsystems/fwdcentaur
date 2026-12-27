//! Compares the new store with the old one: re-derives from the old store what carrying it over must have
//! made of every record and every event, and what must have been added, and holds the new one to that. The two
//! are brought together by the nonces of their events and by nothing that whoever made the new store says.

use std::collections::BTreeMap;

use crate::definitions::{check_lines, check_required, DefinitionTable, Translation};
use crate::findings::Findings;
use crate::store::{Id, Store};

mod added;
mod content;
mod not_carried;
mod pairing;
mod row_order;

#[cfg(test)]
pub use content::AbsentReference;
pub use content::{CarriedAsItIs, JsonIds};
pub use not_carried::{Account, Reason};
pub use pairing::{EventPair, Pairing};
pub use row_order::TableOrder;

/// What the comparison made on the way, for the report.
pub struct Comparison {
    pub pairing: Pairing,
    pub event_pairs: Vec<EventPair>,
    /// The old records that have no partner by the rules, each with the reason.
    pub not_carried: BTreeMap<Id, Reason>,
    pub account: Account,
    pub carried_as_it_is: CarriedAsItIs,
    /// The time that added events bear but for the comments of holds; none where the old store has no event.
    pub time_of_additions: Option<u64>,
    /// How each component's rows stand against the old store's. A difference here fails nothing.
    pub row_order: Vec<TableOrder>,
}

pub fn compare(old: &Store, new: &Store, table: &DefinitionTable, findings: &mut Findings) -> Comparison {
    let holds = added::Holds::of(old);
    let pairing = pairing::pair(old, new, |record| holds.puts_on_hold(record), findings);
    let translation = Translation::new(old, table, &pairing.records);
    check_lines(table, old, new, findings);
    let not_carried = not_carried::records_not_carried(old, table);
    check_required(table, old, |id| !not_carried.contains_key(&id), new, findings);
    let account = not_carried::check(old, &pairing, &not_carried, findings);
    let time_of_additions = added::check((old, new), &pairing, &translation, table, &holds, findings);
    let carried_as_it_is = content::check((old, new), &pairing, &translation, table, &holds, findings);
    let row_order = row_order::compare(old, new, &pairing, &translation);
    let event_pairs = pairing.of_events(old, new).map(EventPair::of).collect();
    Comparison { pairing, event_pairs, not_carried, account, carried_as_it_is, time_of_additions, row_order }
}

#[cfg(test)]
mod tests;
