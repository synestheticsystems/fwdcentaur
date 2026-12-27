//! The new store's records counted by kind, and what fwd can and cannot read of them. fwd lists a kind by a
//! read over several components, which passes over a record that is not in every one of them and says nothing;
//! and no read of its selects more than SQLite takes the ids of in one statement.

use std::collections::{BTreeMap, BTreeSet};

use crate::comparison::Pairing;
use crate::definitions::Label::{self, Commons, Own};
use crate::definitions::{own_property, Projects};
use crate::findings::{Check, Findings, Side};
use crate::store::{Component, Id, Property, Store};

mod kinds;

use kinds::{RecordKind, KINDS, MESSAGES_SELECTED_BY, PLACED, PLACEMENT, READ_AT_THE_START};

/// The most records of one kind that a store may hold, in a project or over all of them: what a statement of
/// SQLite's can name, with room to grow.
const MOST_OF_A_KIND: u64 = 30_000;

/// The most ids that a statement can name.
const MOST_SELECTED: u64 = 32_766;

/// How many records of each kind the new store holds.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Census {
    /// By the kind and the UUID of the project, a kind of which a project has none too.
    pub by_project: BTreeMap<(&'static str, String), u64>,
    /// Over every project, of the kinds that fwd reads so.
    pub over_the_node: BTreeMap<&'static str, u64>,
}

/// Counts the records of the new store and checks that fwd can read them.
pub fn take(old: &Store, new: &Store, pairing: &Pairing, findings: &mut Findings) -> Census {
    let members: BTreeMap<&'static str, BTreeSet<Id>> =
        KINDS.iter().map(|kind| (kind.name, in_all(kind.marks, |label| listed(new, label)))).collect();
    for kind in &KINDS {
        check_whole_read(new, kind, &members[kind.name], findings);
    }
    check_placed(new, &members, findings);
    check_happened(old, new, pairing, &members["message"], findings);
    check_selected_by(new, &members["message"], findings);
    let census = Census::of(new, &members, &uuids_of_projects(new, findings));
    for name in census.past_the_bound() {
        findings.in_store(Check::TooManyOfAKind, Side::New, None, Some(name));
    }
    census
}

impl Census {
    fn of(new: &Store, members: &BTreeMap<&'static str, BTreeSet<Id>>, uuids: &BTreeMap<Id, String>) -> Self {
        let projects = Projects::of_the_new(new);
        let mut census = Self::default();
        for (kind, members) in members {
            for uuid in uuids.values() {
                census.by_project.insert((kind, uuid.clone()), 0);
            }
            let named = members.iter().filter_map(|id| projects.one_of_record(&new.records[id]));
            for uuid in named.filter_map(|project| uuids.get(&project)) {
                *census.by_project.entry((kind, uuid.clone())).or_default() += 1;
            }
        }
        census.over_the_node = READ_AT_THE_START.map(|kind| (kind, members[kind].len() as u64)).into();
        census
    }

    /// Every count that is more than fwd reads at once, by the kind and where it was counted.
    fn past_the_bound(&self) -> Vec<String> {
        let by_project =
            self.by_project.iter().map(|((kind, project), number)| (format!("{kind} in {project}"), number));
        let whole =
            self.over_the_node.iter().map(|(kind, number)| (format!("{kind} in every project together"), number));
        by_project.chain(whole).filter(|(_, number)| **number > MOST_OF_A_KIND).map(|(name, _)| name).collect()
    }
}

/// Each project of the new store with its UUID, which is kept as a collaborative text. A project without one, or with
/// one that another has too, is a finding: fwd finds a project by its UUID and opens none where two have it, and the
/// counts are given by it.
fn uuids_of_projects(new: &Store, findings: &mut Findings) -> BTreeMap<Id, String> {
    let uuid = component(new, Own("project")).and_then(|project| new.catalog.property_of(project, "uuid"));
    let uuid_of = |id: &Id| {
        let text = new.records[id].state.as_ref()?.texts.get(&uuid?)?;
        (!text.is_empty()).then_some(text)
    };
    let projects = listed(new, Own("project"));
    let mut projects_with: BTreeMap<&String, u32> = BTreeMap::new();
    for uuid in projects.iter().filter_map(uuid_of) {
        *projects_with.entry(uuid).or_default() += 1;
    }
    let mut uuids = BTreeMap::new();
    for id in projects {
        match uuid_of(&id).filter(|uuid| projects_with[uuid] == 1) {
            Some(uuid) => {
                uuids.insert(id, uuid.clone());
            }
            None => findings.in_store(Check::ProjectWithoutUuid, Side::New, Some(id), None),
        }
    }
    uuids
}

/// The component of the new catalog with this label.
fn component(new: &Store, label: Label) -> Option<Id> {
    let text = label.to_string();
    let mut found = new.catalog.labelled(&text);
    found.next()
}

/// The records that the engine lists as in the component.
fn listed(new: &Store, label: Label) -> BTreeSet<Id> {
    let listed = component(new, label).and_then(|component| new.memberships.get(&Component::Defined(component)));
    let mut listed = listed.cloned().unwrap_or_default();
    listed.retain(|id| new.records.contains_key(id));
    listed
}

/// Those of them that have a row in the component's table too, as a read needs.
fn read_from(new: &Store, label: Label) -> BTreeSet<Id> {
    let table = component(new, label).and_then(|component| new.tables.get(&Component::Defined(component)));
    let rows: BTreeSet<Id> = table.into_iter().flat_map(|table| table.ids.iter().copied()).collect();
    &listed(new, label) & &rows
}

fn in_all(labels: &[Label], records_in: impl Fn(Label) -> BTreeSet<Id>) -> BTreeSet<Id> {
    let all = labels.iter().map(|label| records_in(*label));
    all.reduce(|some, more| &some & &more).unwrap_or_default()
}

/// Whether a whole read of the kind finds every record of it.
fn check_whole_read(new: &Store, kind: &RecordKind, marked: &BTreeSet<Id>, findings: &mut Findings) {
    let asked_for = [kind.marks, kind.besides].concat();
    let found = in_all(&asked_for, |label| read_from(new, label));
    findings.count(format!("records of the new store by their mark: {}", kind.name), marked.len() as u64);
    findings.count(format!("records of the new store by a whole read: {}", kind.name), found.len() as u64);
    for id in marked.difference(&found) {
        findings.in_store(Check::NotInEveryComponentOfItsKind, Side::New, Some(*id), Some(kind.name.to_owned()));
    }
}

/// Whether every record that is placed in a project is of one of the kinds that are.
fn check_placed(new: &Store, members: &BTreeMap<&'static str, BTreeSet<Id>>, findings: &mut Findings) {
    let placed = listed(new, PLACEMENT);
    findings.count("records of the new store that are placed in a project", placed.len() as u64);
    for id in placed {
        if PLACED.iter().filter(|kind| members[**kind].contains(&id)).count() != 1 {
            let name = Some(PLACEMENT.to_string());
            findings.in_store(Check::NotInEveryComponentOfItsKind, Side::New, Some(id), name);
        }
    }
}

/// Whether the messages that are in the component of an edit are what the old messages became that some event
/// edited, and so of a resolving.
fn check_happened(old: &Store, new: &Store, pairing: &Pairing, messages: &BTreeSet<Id>, findings: &mut Findings) {
    for (label, time) in [(Commons("records.edited"), "edited"), (Commons("records.closed"), "resolved")] {
        let time_of = own_property(old, "message", time);
        let setting = old
            .events
            .iter()
            .filter(|event| event.entries().any(|(property, value)| Some(*property) == time_of && value.is_some()));
        let happened: BTreeSet<Id> = setting.map(|event| event.record).collect();
        let became: BTreeSet<Id> = happened.iter().filter_map(|id| pairing.records.get(id)).copied().collect();
        let found = &listed(new, label) & messages;
        findings.count(format!("messages of the old store that were {time}"), happened.len() as u64);
        findings.count(format!("messages of the new store in {label}"), found.len() as u64);
        for id in found.symmetric_difference(&became) {
            findings.in_store(Check::EditedOrResolvedDiffer, Side::New, Some(*id), Some(label.to_string()));
        }
    }
}

/// Whether each property that fwd selects messages by has a holder, where the store is too large to be loaded
/// at once.
fn check_selected_by(new: &Store, messages: &BTreeSet<Id>, findings: &mut Findings) {
    for (label, name) in MESSAGES_SELECTED_BY {
        let property = component(new, label).and_then(|component| new.catalog.property_of(component, name));
        let holds = |id: &&Id| property.is_some_and(|id_of| new.records[*id].value(Property::Defined(id_of)).is_some());
        let holders = messages.iter().filter(holds).count() as u64;
        let name = format!("{label}.{name}");
        findings.count(format!("messages of the new store with a value: {name}"), holders);
        if is_unanswerable(new.records.len() as u64, holders) {
            findings.in_store(Check::SelectedByNothing, Side::New, None, Some(name));
        }
    }
}

/// Whether the engine may be unable to select messages by a property, in a store of so many records, where `holders`
/// of the messages have a value of it now. Where no message ever had a value it loads the whole store, by a statement
/// that can name no more than `MOST_SELECTED`. Where one had a value that was cleared since it would answer, and this
/// is true all the same.
fn is_unanswerable(records: u64, holders: u64) -> bool {
    holders == 0 && records > MOST_SELECTED
}

#[cfg(test)]
mod tests;
