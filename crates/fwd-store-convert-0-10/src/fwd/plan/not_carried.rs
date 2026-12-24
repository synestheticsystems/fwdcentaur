//! The records of an old store that have none in the new one. Everything that a node made is carried but for
//! what is named here, so whatever is left behind is left behind for a reason that a person can read.

use std::collections::{BTreeMap, HashMap};
use std::fmt;

use super::moves::moved_declarations;
use crate::carry::c8df01cc::shapes::{EventBody, Id32, ModelId, PropertyId, SystemModel, SystemProperty};
use crate::carry::c8df01cc::survey::{Record, Survey};
use crate::fwd::commons::table::Sort;
use crate::fwd::commons::Minted;
use crate::fwd::former::kinds::Kind;
use crate::fwd::former::own::Own;
use crate::fwd::refusal::Refusal;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Reason {
    SystemRoot,
    MintedDefinition,
    MintedKindOfEdge,
    /// The definition of a property of fwd's own whose every value moves, or its declaration.
    MovedDefinition,
    /// A record that fwd passes over as if it were not there.
    UndoneSessionRecord,
}

impl Reason {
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

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.words())
    }
}

#[derive(Debug, Default)]
pub struct NotCarried(HashMap<Id32, Reason>);

impl NotCarried {
    /// The records of `survey` that stay behind, with what stands in the way of leaving them.
    pub fn of(survey: &Survey, own: &Own, minted: &Minted) -> (Self, Vec<Refusal>) {
        let mut not_carried = Self::default();
        let mut refused = Vec::new();
        let edge_kind = ModelId::EntityId(minted.component("graph.edge_kind").old);
        for line in &minted.lines {
            let (reason, component) = match line.of {
                Sort::Component => (Reason::MintedDefinition, ModelId::System(SystemModel::Model)),
                Sort::Property => (Reason::MintedDefinition, ModelId::System(SystemModel::Property)),
                Sort::Declaration => (Reason::MintedDefinition, ModelId::System(SystemModel::ModelProperty)),
                Sort::EdgeKind => (Reason::MintedKindOfEdge, edge_kind),
            };
            match survey.record(&line.old) {
                Some(record) => refused.extend(not_carried.leave(record, reason, component)),
                None => refused.push(Refusal::MintedNotInStore { id: line.old }),
            }
        }
        for declaration in moved_declarations(own) {
            let definition = (declaration.property, SystemModel::Property);
            for (id, component) in [definition, (declaration.id, SystemModel::ModelProperty)] {
                let record = survey.record(&id).expect("a definition of the catalog is a record");
                refused.extend(not_carried.leave(record, Reason::MovedDefinition, ModelId::System(component)));
            }
        }
        if let Some(undone) = own.property(Kind::SessionConversation.component(), "undone") {
            let is_undone = |record: &&Record| record.value(&PropertyId::EntityId(undone)).is_some();
            let undone = survey.records.iter().filter(is_undone);
            not_carried.0.extend(undone.map(|record| (record.id, Reason::UndoneSessionRecord)));
        }
        refused.extend(not_carried.leave_the_root(survey));
        (not_carried, refused)
    }

    /// Leaves `record`, unless it holds more than the creation event that puts it into `component`: that
    /// would be lost, and nobody told.
    fn leave(&mut self, record: &Record, reason: Reason, component: ModelId) -> Option<Refusal> {
        self.0.insert(record.id, reason);
        let is_plain = record.events.len() == 1 && record.memberships == [component];
        (!is_plain).then_some(Refusal::MoreThanLeft { record: record.id, reason })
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
                self.0.insert(record.id, Reason::SystemRoot);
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

    pub fn records(&self) -> impl Iterator<Item = (&Id32, Reason)> {
        self.0.iter().map(|(record, reason)| (record, *reason))
    }

    /// How many records, and how many events of theirs, are left for each reason.
    pub fn counts(&self, survey: &Survey) -> BTreeMap<Reason, (usize, usize)> {
        let mut counts = BTreeMap::from(Reason::ALL.map(|reason| (reason, (0, 0))));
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

#[cfg(test)]
mod tests;
