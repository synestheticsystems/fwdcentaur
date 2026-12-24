//! The old records that are not carried over, each for one of five reasons, and that nothing is lost with
//! them: a record that holds more than its reason accounts for is a finding.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use super::pairing::Pairing;
use crate::definitions::{moved_properties, own_component, own_property, Kind, Table};
use crate::findings::{Check, Findings, Pair, Side};
use crate::store::{BuiltInComponent, BuiltInProperty, Component, Id, Origin, Property, Record, Store};

/// Why an old record has no partner.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reason {
    /// The new format has no such record.
    SystemRoot,
    /// The new store has the Commons' present mint instead.
    MintedDefinition,
    MintedKindOfEdge,
    /// A property of fwd's own whose values stand under a general component's now, or its declaration.
    MovedDefinition,
    /// The record of a conversation that its session was undone from, which nothing reads.
    UndoneSessionRecord,
}

impl Reason {
    pub const ALL: [Reason; 5] = [
        Reason::SystemRoot,
        Reason::MintedDefinition,
        Reason::MintedKindOfEdge,
        Reason::MovedDefinition,
        Reason::UndoneSessionRecord,
    ];
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Reason::SystemRoot => "system root",
            Reason::MintedDefinition => "minted definition",
            Reason::MintedKindOfEdge => "minted kind of edge",
            Reason::MovedDefinition => "moved definition",
            Reason::UndoneSessionRecord => "undone session record",
        })
    }
}

/// The records that must not be carried, by what the old store says of them.
pub fn records_left(old: &Store, table: &Table) -> BTreeMap<Id, Reason> {
    let mut left = BTreeMap::new();
    for line in table.lines() {
        if old.records.contains_key(&line.old_id) {
            let edge = line.kind == Kind::Edge;
            left.insert(line.old_id, if edge { Reason::MintedKindOfEdge } else { Reason::MintedDefinition });
        }
    }
    let moved: BTreeSet<Id> = moved_properties(old).into_iter().map(|property| property.old).collect();
    left.extend(moved.iter().map(|id| (*id, Reason::MovedDefinition)));
    for (id, declaration) in &old.catalog.declarations {
        if declaration.property.is_some_and(|property| moved.contains(&property)) {
            left.insert(*id, Reason::MovedDefinition);
        }
    }
    let conversations = own_component(old, "sessionconversation");
    let undone = own_property(old, "sessionconversation", "undone");
    for (id, record) in &old.records {
        if is_system_root(old, record) {
            left.insert(*id, Reason::SystemRoot);
        }
        let conversation =
            conversations.is_some_and(|component| record.components.contains(&Component::Defined(component)));
        if conversation && undone.is_some_and(|undone| record.value(undone).is_some()) {
            left.insert(*id, Reason::UndoneSessionRecord);
        }
    }
    left
}

/// Whether the record is the old system's root: made outside every system, in the component that is the
/// root's own, with that component's one property and no later event.
fn is_system_root(old: &Store, record: &Record) -> bool {
    let events: Vec<_> = old.events_of(record).collect();
    let [creation] = events[..] else { return false };
    creation.origin == Origin::Creation { root: None }
        && creation.memberships().eq([Component::BuiltIn(BuiltInComponent::System)])
        && creation.entries().map(|(property, _)| *property).eq([Property::BuiltIn(BuiltInProperty::Item)])
        && creation.text_changes().next().is_none()
}

/// Whether the records without a partner are those that must have none, and hold no more than the reason
/// for leaving them accounts for. Counts what was carried and what was left, which adds up to the store.
pub fn check(old: &Store, pairing: &Pairing, left: &BTreeMap<Id, Reason>, findings: &mut Findings) {
    // The account names every reason, those too that nothing was left for.
    for reason in Reason::ALL {
        findings.count(format!("old records: {reason}"), 0);
        findings.count(format!("old events: {reason}"), 0);
    }
    for (id, record) in &old.records {
        let partner = pairing.records.get(id).map(|new| Pair { old: *id, new: *new });
        let account = match (left.get(id), partner) {
            (None, partner) => {
                if partner.is_none() {
                    findings.in_store(Check::OldRecordWithoutPartner, Side::Old, Some(*id), None);
                }
                "carried".to_owned()
            }
            (Some(reason), partner) => {
                if let Some(pair) = partner {
                    findings.between_named(Check::LeftRecordWithPartner, pair, reason.to_string());
                }
                if *reason != Reason::UndoneSessionRecord && (record.events.len() != 1 || record.components.len() != 1)
                {
                    let name = Some(reason.to_string());
                    findings.in_store(Check::LeftRecordHoldsMore, Side::Old, Some(*id), name);
                }
                reason.to_string()
            }
        };
        findings.count(format!("old records: {account}"), 1);
        findings.count(format!("old events: {account}"), record.events.len() as u64);
        for event in old.events_of(record) {
            match (left.get(id), pairing.events.get(&event.id)) {
                (None, None) => findings.in_store(Check::OldEventWithoutPartner, Side::Old, Some(event.id), None),
                (Some(reason), Some(new)) => {
                    let pair = Pair { old: event.id, new: *new };
                    findings.between_named(Check::LeftRecordWithPartner, pair, reason.to_string());
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests;
