//! The old records that are not carried over, each for one of five reasons, and that nothing is lost with
//! them: a record that holds more than its reason accounts for is a finding.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use super::pairing::Pairing;
use crate::definitions::{moved_properties, own_component, own_property, DefinitionTable, Kind};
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
    /// A property of fwd's own whose values stand under another component's now, or its own component's declaration
    /// of it.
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

/// How many of the old store's records and events were carried, how many were not for each reason, and how many
/// should have been and were not. The three add up to the store.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Account {
    pub carried: Tally,
    /// Of every reason, those too that no record has.
    pub not_carried: BTreeMap<Reason, Tally>,
    /// Of what must be carried, what has no partner. Each is a fault.
    pub without_partner: Tally,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub records: u64,
    pub events: u64,
}

impl Account {
    /// What became of the records, each with how many there were. What should have a partner and has none is named
    /// only where there is any, so that a store that passes has a line for what may be and no other.
    pub fn lines(&self) -> impl Iterator<Item = (String, Tally)> + '_ {
        let not_carried = self.not_carried.iter().map(|(reason, tally)| (reason.to_string(), *tally));
        let without_partner = (self.without_partner != Tally::default()).then_some(self.without_partner);
        let without_partner = without_partner.map(|tally| ("without a partner".to_owned(), tally));
        std::iter::once(("carried".to_owned(), self.carried)).chain(not_carried).chain(without_partner)
    }

    /// Where a record or an event is counted.
    fn tally(&mut self, reason: Option<&Reason>, has_partner: bool) -> &mut Tally {
        match reason {
            Some(reason) => self.not_carried.entry(*reason).or_default(),
            None if has_partner => &mut self.carried,
            None => &mut self.without_partner,
        }
    }
}

/// The records that must not be carried, by what the old store says of them.
pub fn records_not_carried(old: &Store, table: &DefinitionTable) -> BTreeMap<Id, Reason> {
    let mut not_carried = BTreeMap::new();
    for line in table.lines() {
        if old.records.contains_key(&line.old_id) {
            let edge = line.kind == Kind::Edge;
            not_carried.insert(line.old_id, if edge { Reason::MintedKindOfEdge } else { Reason::MintedDefinition });
        }
    }
    let moved: BTreeSet<Id> = moved_properties(old).collect();
    not_carried.extend(moved.iter().map(|id| (*id, Reason::MovedDefinition)));
    for (id, declaration) in &old.catalog.declarations {
        let property = declaration.property.filter(|property| moved.contains(property));
        let definition = property.and_then(|property| old.catalog.properties.get(&property));
        if definition.is_some_and(|definition| definition.component == declaration.component) {
            not_carried.insert(*id, Reason::MovedDefinition);
        }
    }
    let conversations = own_component(old, "sessionconversation");
    let undone = own_property(old, "sessionconversation", "undone");
    for (id, record) in &old.records {
        if is_system_root(old, record) {
            not_carried.insert(*id, Reason::SystemRoot);
        }
        let conversation =
            conversations.is_some_and(|component| record.components.contains(&Component::Defined(component)));
        if conversation && undone.is_some_and(|undone| record.value(undone).is_some()) {
            not_carried.insert(*id, Reason::UndoneSessionRecord);
        }
    }
    not_carried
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

/// Whether the record holds no more than the reason for leaving it accounts for.
fn holds_no_more(old: &Store, record: &Record, reason: Reason) -> bool {
    match reason {
        Reason::UndoneSessionRecord => is_a_conversation_alone(old, record),
        Reason::MovedDefinition => is_a_definition_alone(old, record),
        // The root is told by all that it holds, and the id of what was minted is the hash of its creation event.
        Reason::SystemRoot | Reason::MintedDefinition | Reason::MintedKindOfEdge => {
            record.events.len() == 1 && record.components.len() == 1
        }
    }
}

/// Whether the record is the definition of a property, or a declaration, and nothing else: one event, which adds it
/// to the one component, writes each of that component's properties once, and writes no text.
fn is_a_definition_alone(old: &Store, record: &Record) -> bool {
    use BuiltInProperty as Key;
    let events: Vec<_> = old.events_of(record).collect();
    let [creation] = events[..] else { return false };
    let components: Vec<_> = creation.memberships().collect();
    let properties: &[Key] = match components[..] {
        [Component::BuiltIn(BuiltInComponent::Property)] => {
            &[Key::Name, Key::MintedFor, Key::Backend, Key::ValueType, Key::TargetModel]
        }
        [Component::BuiltIn(BuiltInComponent::Declaration)] => &[Key::Model, Key::Property, Key::Optional],
        _ => return false,
    };
    let written = creation.entries().map(|(property, _)| *property);
    written.eq(properties.iter().map(|property| Property::BuiltIn(*property)))
        && creation.text_changes().next().is_none()
}

/// Whether the record is a conversation's and nothing else: in the one component of these, with no event that writes
/// what was not made for it.
fn is_a_conversation_alone(old: &Store, record: &Record) -> bool {
    let Some(conversations) = own_component(old, "sessionconversation") else { return false };
    let made_for_it = |property: Id| {
        let definition = old.catalog.properties.get(&property);
        definition.is_some_and(|definition| definition.component == Some(conversations))
    };
    record.components.iter().eq([&Component::Defined(conversations)])
        && old.events_of(record).all(|event| {
            let mut values = event.entries().map(|(property, _)| property);
            values.all(|property| matches!(property, Property::Defined(id) if made_for_it(*id)))
                && event.text_changes().flat_map(|change| change.edit.keys()).all(made_for_it)
        })
}

/// Whether the records without a partner are those that must have none, and hold no more than the reason
/// for leaving them accounts for.
pub fn check(old: &Store, pairing: &Pairing, not_carried: &BTreeMap<Id, Reason>, findings: &mut Findings) -> Account {
    let mut account =
        Account { not_carried: Reason::ALL.map(|reason| (reason, Tally::default())).into(), ..Account::default() };
    for (id, record) in &old.records {
        let reason = not_carried.get(id);
        let partner = pairing.records.get(id).map(|new| Pair { old: *id, new: *new });
        match (reason, partner) {
            (None, None) => findings.in_store(Check::OldRecordWithoutPartner, Side::Old, Some(*id), None),
            (Some(reason), Some(pair)) => {
                findings.between_named(Check::RecordNotCarriedHasPartner, pair, reason.to_string());
            }
            _ => {}
        }
        if let Some(reason) = reason.filter(|reason| !holds_no_more(old, record, **reason)) {
            findings.in_store(Check::RecordNotCarriedHoldsMore, Side::Old, Some(*id), Some(reason.to_string()));
        }
        account.tally(reason, partner.is_some()).records += 1;
        for event in old.events_of(record) {
            let partner = pairing.events.get(&event.id).map(|new| Pair { old: event.id, new: *new });
            match (reason, partner) {
                (None, None) => findings.in_store(Check::OldEventWithoutPartner, Side::Old, Some(event.id), None),
                (Some(reason), Some(pair)) => {
                    findings.between_named(Check::RecordNotCarriedHasPartner, pair, reason.to_string());
                }
                _ => {}
            }
            account.tally(reason, partner.is_some()).events += 1;
        }
    }
    account
}

#[cfg(test)]
mod tests;
