//! Compares the new store with the old one: re-derives from the old store what carrying it over must have
//! made of every record and every event, and holds the new one to that. The two are brought together by
//! the nonces of their events and by nothing that whoever made the new store says.

use std::collections::BTreeMap;

use crate::definitions::{check_lines, check_required, minted_ids, Table, Translation};
use crate::findings::{Check, Findings, Side};
use crate::store::{Id, Store};

mod descriptions;
mod events;
mod left;
mod messages;
mod pairing;
mod present;
mod row_order;
mod values;

pub use left::Reason;
pub use row_order::TableOrder;
pub use values::AbsentReference;

/// What the comparison made on the way, for the report.
pub struct Comparison {
    /// The old records that have no partner by the rules, each with the reason.
    pub left: BTreeMap<Id, Reason>,
    /// References to records that the old store does not hold.
    pub absent_references: Vec<AbsentReference>,
    /// The old messages whose status alone says that they were resolved. They are carried so.
    pub resolved_at_no_time: Vec<Id>,
    /// How each component's rows stand against the old store's. A difference here fails nothing.
    pub row_order: Vec<TableOrder>,
}

pub fn compare(old: &Store, new: &Store, table: &Table, findings: &mut Findings) -> Comparison {
    let pairing = pairing::pair(old, new, findings);
    let translation = Translation::new(old, table, &pairing.records);
    check_lines(table, old, new, findings);
    let left = left::records_left(old, table);
    check_required(table, old, |id| !left.contains_key(&id), new, findings);
    left::check(old, &pairing, &left, findings);
    check_added(new, &pairing, table, findings);

    let mut values = values::ValueRules::new(old, new, &translation);
    let descriptions = descriptions::Descriptions::of(old, table);
    let messages = messages::Messages::of(old, table);
    events::check(old, new, &pairing, &translation, (&descriptions, &messages), &mut values, findings);
    descriptions.check(old, new, &pairing, findings);
    let resolved_at_no_time = messages.check(old, findings);
    present::check(old, new, &pairing, &translation, (&descriptions, &messages), &values, findings);
    let absent_references = values.finish(findings);
    let row_order = row_order::compare(old, new, &pairing, &translation);
    Comparison { left, absent_references, resolved_at_no_time, row_order }
}

/// Whether every new record without a partner is a definition of the Commons' mint, each with its
/// creation event alone.
fn check_added(new: &Store, pairing: &pairing::Pairing, table: &Table, findings: &mut Findings) {
    let minted = minted_ids(table);
    for (id, record) in &new.records {
        if pairing.has_new_record(*id) {
            continue;
        }
        if !minted.contains(id) {
            findings.in_store(Check::NewRecordWithoutPartner, Side::New, Some(*id), None);
        } else if record.events.len() != 1 {
            findings.in_store(Check::AddedRecordWithSecondEvent, Side::New, Some(*id), None);
        } else {
            findings.count("new records without a partner: definitions of the Commons' mint", 1);
        }
    }
}

#[cfg(test)]
mod tests;
