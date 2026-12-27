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
                Some(record) => refused.extend(not_carried.leave(record, reason)),
                None => refused.push(Refusal::MintedNotInStore { id: line.old }),
            }
        }
        for declaration in moved_declarations(own) {
            for id in [declaration.property, declaration.id] {
                let record = survey.record(&id).expect("a definition of the catalog is a record");
                refused.extend(not_carried.leave(record, WhyLeft::MovedDefinition));
            }
        }
        if let Some(undone) = own.property(Kind::SessionConversation.component(), "undone") {
            let is_undone = |record: &&Record| record.value(&PropertyId::EntityId(undone)).is_some();
            let undone = survey.records.iter().filter(is_undone);
            not_carried.0.extend(undone.map(|record| (record.id, WhyLeft::UndoneSessionRecord)));
        }
        refused.extend(not_carried.leave_the_root(survey));
        (not_carried, refused)
    }

    /// Leaves `record`, unless it holds more than its creation event, which would be lost, and nobody told.
    /// That event says no more than was looked for: a minted record's id is the hash of it, and one that adds
    /// a definition to a second component makes no definition that the catalog reads.
    fn leave(&mut self, record: &Record, reason: WhyLeft) -> Option<Refusal> {
        self.0.insert(record.id, reason);
        (record.events.len() > 1).then_some(Refusal::MoreThanLeft { record: record.id, reason })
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

#[cfg(test)]
mod tests;
