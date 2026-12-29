//! The records of an old store that have none in the new one. Everything that a node made is carried but for
//! what is named here, so whatever is left behind is left behind for a reason that a person can read.

use std::collections::{BTreeMap, HashMap};
use std::fmt;

use super::moves::moved_declarations;
use crate::carry::c8df01cc::shapes::{EventBody, Id32, ModelId, Operation, PropertyId, SystemModel, SystemProperty};
use crate::carry::c8df01cc::survey::{Catalog, Record, Survey};
use crate::carry::change::text_keys;
use crate::fwd::commons::table::Sort;
use crate::fwd::commons::Minted;
use crate::fwd::former::kinds::Kind;
use crate::fwd::former::own::Own;
use crate::fwd::refusal::Refusal;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WhyLeft {
    SystemRoot,
    MintedDefinition,
    MintedKindOfEdge,
    /// The definition of a property of fwd's own whose every value moves, or its declaration.
    MovedDefinition,
    /// A record that fwd passes over as if it were not there.
    UndoneSessionRecord,
}

impl WhyLeft {
    pub const ALL: [Self; 5] = [
        Self::SystemRoot,
        Self::MintedDefinition,
        Self::MintedKindOfEdge,
        Self::MovedDefinition,
        Self::UndoneSessionRecord,
    ];

    pub fn words(self) -> &'static str {
        match self {
            Self::SystemRoot => "system root",
            Self::MintedDefinition => "minted definition",
            Self::MintedKindOfEdge => "minted kind of edge",
            Self::MovedDefinition => "moved definition",
            Self::UndoneSessionRecord => "undone session record",
        }
    }
}

impl fmt::Display for WhyLeft {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.words())
    }
}

#[derive(Debug, Default)]
pub struct NotCarried(HashMap<Id32, WhyLeft>);

impl NotCarried {
    /// The records of `survey` that stay behind, with what stands in the way of leaving them.
    pub fn of(survey: &Survey, own: &Own, minted: &Minted) -> (Self, Vec<Refusal>) {
        let mut not_carried = Self::default();
        let mut refused = Vec::new();
        for line in &minted.lines {
            let reason = match line.of {
                Sort::Component | Sort::Property | Sort::Declaration => WhyLeft::MintedDefinition,
                Sort::EdgeKind => WhyLeft::MintedKindOfEdge,
            };
            match survey.record(&line.old) {
                // Its id is the hash of its creation event, so that says what the Commons minted and no more.
                Some(record) => refused.extend(not_carried.leave(record, reason, record.events.len() == 1)),
                None => refused.push(Refusal::MintedNotInStore { id: line.old }),
            }
        }
        for declaration in moved_declarations(own) {
            let record = |id| survey.record(id).expect("a definition of the catalog is a record");
            let (property, declares) = (record(&declaration.property), record(&declaration.id));
            refused.extend(not_carried.leave(property, WhyLeft::MovedDefinition, is_a_plain_definition(property)));
            // One that takes another component's property for its own says more than that a property moved.
            let is_of_its_own = survey.catalog.properties[&property.id].minted_for == Some(declaration.model);
            let is_all = is_of_its_own && is_a_plain_definition(declares);
            refused.extend(not_carried.leave(declares, WhyLeft::MovedDefinition, is_all));
        }
        refused.extend(not_carried.leave_the_undone(survey, own));
        refused.extend(not_carried.leave_the_root(survey));
        (not_carried, refused)
    }

    /// Leaves `record`, and refuses it unless what it is left for `is_all` that it holds: the rest would be lost,
    /// and nobody told.
    fn leave(&mut self, record: &Record, reason: WhyLeft, is_all: bool) -> Option<Refusal> {
        self.0.insert(record.id, reason);
        (!is_all).then_some(Refusal::MoreThanLeft { record: record.id, reason })
    }

    /// Leaves the conversations that were undone. A record that is in no conversation's component is none,
    /// whatever it holds under the property.
    fn leave_the_undone(&mut self, survey: &Survey, own: &Own) -> Vec<Refusal> {
        let label = Kind::SessionConversation.component();
        let (Some(component), Some(undone)) = (own.component(label), own.property(label, "undone")) else {
            return Vec::new();
        };
        let is_undone = |record: &&Record| {
            record.memberships.contains(&ModelId::EntityId(component))
                && record.value(&PropertyId::EntityId(undone)).is_some()
        };
        let undone = survey.records.iter().filter(is_undone);
        let left = undone.filter_map(|record| {
            let is_all = is_wholly_of(record, component, &survey.catalog);
            self.leave(record, WhyLeft::UndoneSessionRecord, is_all)
        });
        left.collect()
    }

    /// Leaves the system root, which every record that a node made names. Whatever names none, and is not in
    /// the table, came from somewhere that this conversion knows nothing of.
    fn leave_the_root(&mut self, survey: &Survey) -> Vec<Refusal> {
        let mut refused = Vec::new();
        let mut root = None;
        for record in &survey.records {
            if record.memberships.contains(&ModelId::System(SystemModel::System)) {
                if root.is_some() || !is_a_plain_root(record) {
                    refused.push(Refusal::NoPlainRoot { record: record.id });
                    continue;
                }
                root = Some(record.id);
                self.0.insert(record.id, WhyLeft::SystemRoot);
            }
        }
        for record in &survey.records {
            let EventBody::Genesis { system, .. } = &record.genesis().body else { continue };
            match system {
                Some(named) if root != Some(*named) => {
                    refused.push(Refusal::OfAnotherRoot { record: record.id, root: *named })
                }
                None if !self.0.contains_key(&record.id) => refused.push(Refusal::MadeOutside { record: record.id }),
                Some(_) | None => {}
            }
        }
        refused
    }

    pub fn contains(&self, record: &Id32) -> bool {
        self.0.contains_key(record)
    }

    pub fn records(&self) -> impl Iterator<Item = (&Id32, WhyLeft)> {
        self.0.iter().map(|(record, reason)| (record, *reason))
    }

    /// How many records, and how many events of theirs, are left for each reason.
    pub fn counts(&self, survey: &Survey) -> BTreeMap<WhyLeft, (usize, usize)> {
        let mut counts = BTreeMap::from(WhyLeft::ALL.map(|reason| (reason, (0, 0))));
        for (id, reason) in self.records() {
            let (records, events) = counts.entry(reason).or_default();
            *records += 1;
            *events += survey.record(id).map_or(0, |record| record.events.len());
        }
        counts
    }
}

/// One event, which adds the system component and sets `item` and nothing else.
fn is_a_plain_root(record: &Record) -> bool {
    let [write] = record.writes.as_slice() else { return false };
    let names_none = matches!(record.genesis().body, EventBody::Genesis { system: None, .. });
    let is_all = record.genesis().body.operations().len() == 2 && record.events.len() == 1;
    names_none
        && is_all
        && record.memberships == [ModelId::System(SystemModel::System)]
        && write.property == PropertyId::System(SystemProperty::Item)
}

/// One event, which adds the component of its kind of definition and writes, in one change, values that such a
/// definition has, and nothing else.
fn is_a_plain_definition(record: &Record) -> bool {
    use SystemProperty::*;
    let says: &[SystemProperty] = match record.memberships[..] {
        [ModelId::System(SystemModel::Property)] => &[Name, MintedFor, Backend, ValueType, TargetModel],
        [ModelId::System(SystemModel::ModelProperty)] => &[Model, Property, Optional],
        _ => return false,
    };
    // One is the membership. The other has the values, without which the catalog has no such definition.
    let operations = record.genesis().body.operations();
    let is_one_change =
        |operation: &Operation| matches!(operation, Operation::Backend { operations, .. } if operations.len() == 1);
    record.events.len() == 1
        && operations.len() == 2
        && operations.iter().any(is_one_change)
        && record.writes.iter().all(|write| matches!(write.property, PropertyId::System(of) if says.contains(&of)))
}

/// Whether `record` is in `component` alone, and no event of it writes anything but values and texts of
/// properties that were made for it.
fn is_wholly_of(record: &Record, component: Id32, catalog: &Catalog) -> bool {
    let is_of_it = |property: &PropertyId| match property {
        PropertyId::EntityId(id) => catalog.properties.get(id).is_some_and(|of| of.minted_for == Some(component)),
        PropertyId::Id | PropertyId::System(_) => false,
    };
    // A change that names no text is in one that a change before it named.
    let is_text_of_it = |change: &[u8]| {
        text_keys(change).is_ok_and(|keys| keys.iter().all(|key| PropertyId::parse(key).is_ok_and(|of| is_of_it(&of))))
    };
    let mut operations = record.events.iter().flat_map(|event| event.body.operations());
    record.memberships == [ModelId::EntityId(component)]
        && record.writes.iter().all(|write| is_of_it(&write.property))
        && operations.all(|operation| match operation {
            Operation::Backend { backend, operations } => match backend.as_str() {
                "lww" => true,
                "yrs" => operations.iter().all(|change| is_text_of_it(&change.diff)),
                _ => false,
            },
            Operation::Membership(_) => true,
        })
}

#[cfg(test)]
mod tests;
