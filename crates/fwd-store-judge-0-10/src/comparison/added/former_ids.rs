//! The former ids: by one of these fwd finds a record under an id it had before. Every record has another id in
//! the new store, so each that is of a project gets one, but for the former ids themselves.

use std::collections::{BTreeMap, BTreeSet};

use super::{Added, Making, Rules};
use crate::definitions::{own_component, Projects};
use crate::findings::{Check, Findings, Side};
use crate::store::{Component, Entries, Id, Property, Record, Value};

/// How many characters of an id fwd finds a record by.
const PREFIX: usize = 8;

/// Where the parts of a former id stand in the new store.
struct FormerIdProperties {
    component: Component,
    former: Id,
    project: Property,
    record: Property,
}

pub fn check(rules: &Rules<'_>, added: &Added<'_>, findings: &mut Findings) {
    let expected = former_ids_expected(rules, findings);
    let Some(properties) = properties(rules) else {
        for old in expected.keys() {
            findings.in_store(Check::FormerIdMissing, Side::Old, Some(*old), None);
        }
        // No record can be a whole former id without all three, also where none is needed.
        for (id, _) in added {
            findings.in_store(Check::FormerIdOfNothing, Side::New, Some(*id), None);
        }
        return;
    };
    let mut by_text: BTreeMap<String, Added<'_>> = BTreeMap::new();
    for (id, record) in added {
        by_text.entry(former_text(record, properties.former)).or_default().push((*id, record));
    }
    for (old, (record, project)) in expected {
        let text = old.to_string();
        let found = by_text.remove(&text).unwrap_or_default();
        if found.is_empty() {
            findings.in_store(Check::FormerIdMissing, Side::Old, Some(old), None);
        }
        let making = Making {
            time: rules.time,
            components: [properties.component].into(),
            entries: Entries::from([
                (properties.project, Some(Value::Reference(project))),
                (properties.record, Some(Value::Reference(record))),
            ]),
            text: (properties.former, text),
        };
        for (at, (id, found)) in found.into_iter().enumerate() {
            rules.check_making(id, found, &making, findings);
            if at > 0 {
                findings.in_store(Check::FormerIdTwice, Side::New, Some(id), None);
            }
        }
    }
    for (id, _) in by_text.into_values().flatten() {
        findings.in_store(Check::FormerIdOfNothing, Side::New, Some(id), None);
    }
    check_leads(rules, &properties, added, findings);
}

fn properties(rules: &Rules<'_>) -> Option<FormerIdProperties> {
    Some(FormerIdProperties {
        component: rules.component("formerid")?,
        former: rules.text_key("formerid", "former")?,
        project: rules.property("formerid", "project")?,
        record: rules.property("formerid", "record")?,
    })
}

/// The former id that a record holds, empty where it holds none.
fn former_text(record: &Record, former: Id) -> String {
    record.state.as_ref().and_then(|state| state.texts.get(&former)).cloned().unwrap_or_default()
}

/// Every old record that a former id must lead from, with its partner and the partner of its project. A record
/// that names no project, or two, could be found by no former id, and is a finding.
fn former_ids_expected(rules: &Rules<'_>, findings: &mut Findings) -> BTreeMap<Id, (Id, Id)> {
    let own = |label| own_component(rules.old, label).map(Component::Defined);
    let (project, former_id) = (own("project"), own("formerid"));
    let is_in = |record: &Record, component: Option<Component>| {
        component.is_some_and(|component| record.components.contains(&component))
    };
    let projects = Projects::of_the_old(rules.old);
    let mut expected = BTreeMap::new();
    for (id, partner) in &rules.pairing.records {
        let record = &rules.old.records[id];
        let is_definition = record.components.iter().any(|component| matches!(component, Component::BuiltIn(_)));
        if is_definition || is_in(record, project) {
            continue;
        }
        let named = projects.one_of_record(record);
        let named = named.filter(|named| rules.old.records.get(named).is_some_and(|record| is_in(record, project)));
        match named.and_then(|named| rules.translation.record(named)) {
            None => findings.in_store(Check::NotOfOneProject, Side::Old, Some(*id), None),
            Some(_) if is_in(record, former_id) => {}
            Some(named) => {
                expected.insert(*id, (*partner, named));
            }
        }
    }
    expected
}

/// Whether no former id of the new store, those that were carried among them, leads to two records: by the whole of
/// it over every project, where it is no record's id either, and by its first characters in its own. One that leads to
/// none is no fault: a carried one is as it was in the old store.
fn check_leads(rules: &Rules<'_>, properties: &FormerIdProperties, added: &Added<'_>, findings: &mut Findings) {
    let added: BTreeSet<Id> = added.iter().map(|(id, _)| *id).collect();
    let projects = Projects::of_the_new(rules.new);
    // What each former id leads to, and in each project what each beginning of an id does.
    let mut whole: BTreeMap<String, BTreeSet<Option<Id>>> = BTreeMap::new();
    let mut beginnings: BTreeMap<(Id, String), BTreeSet<Option<Id>>> = BTreeMap::new();
    let mut former_ids = Vec::new();
    for (id, record) in &rules.new.records {
        let Some(project) = projects.one_of_record(record) else { continue };
        beginnings.entry((project, beginning(&id.to_string()))).or_default().insert(Some(*id));
        if record.components.contains(&properties.component) {
            let text = former_text(record, properties.former);
            let leads_to = record.value(properties.record).and_then(Value::as_reference);
            whole.entry(text.clone()).or_default().insert(leads_to);
            beginnings.entry((project, beginning(&text))).or_default().insert(leads_to);
            former_ids.push((*id, project, text));
        }
    }
    for (id, project, text) in former_ids {
        let which = if added.contains(&id) { "added" } else { "carried" };
        findings.count(format!("former ids: {which}"), 1);
        let is_a_record_s = Id::from_text(&text).is_some_and(|id| rules.new.records.contains_key(&id));
        if is_a_record_s || whole[&text].len() > 1 {
            findings.in_store(Check::FormerIdNotItsOwn, Side::New, Some(id), Some(which.to_owned()));
        }
        if beginnings[&(project, beginning(&text))].len() > 1 {
            findings.in_store(Check::FormerIdBeginsAsAnother, Side::New, Some(id), Some(which.to_owned()));
        }
    }
}

fn beginning(id: &str) -> String {
    id.chars().take(PREFIX).collect()
}

#[cfg(test)]
mod tests;
