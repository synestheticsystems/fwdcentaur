use std::collections::BTreeSet;

use super::{check_lines, check_required};
use crate::definitions::{DefinitionTable, DefinitionTableError};
use crate::findings::{Check, Findings};
use crate::store::{BuiltInProperty, Component, Entries, Event, Id, Operation, Property, Store, Value};
use crate::test_stores::carried::{carried, commons_component, creation, general, Events, OLD, TABLE};
use crate::test_stores::pair_of_folders::NEW;

fn faults(table: &DefinitionTable, old: &Store, new: &Store) -> BTreeSet<Check> {
    let mut findings = Findings::default();
    check_lines(table, old, new, &mut findings);
    check_required(table, old, |id| old.made_in_a_node(id), new, &mut findings);
    findings.into_parts().0.into_iter().map(|finding| finding.check).collect()
}

fn faults_after(change: impl FnOnce(&mut Events)) -> BTreeSet<Check> {
    let mut new = carried(&OLD);
    change(&mut new);
    faults(&TABLE, &OLD, &new.store())
}

/// Sets a property of the definition that `event` made.
fn redefine(event: &mut Event, property: BuiltInProperty, value: &str) {
    let changes = event.operations.iter_mut().find_map(|operation| match operation {
        Operation::Changes(changes) => Some(changes),
        _ => None,
    });
    let value = Some(Value::Text(value.to_owned()));
    changes.unwrap()[0].insert(Property::BuiltIn(property), value).unwrap();
}

fn line(label: &str, name: &str) -> (Id, Id) {
    let line = TABLE.property(label, name).unwrap();
    (line.old_id, line.new_id.unwrap())
}

#[test]
fn two_properties_of_one_name_exchanged_in_the_table_are_a_fault() {
    let (created, edited) = (line("records.created", "by").1.to_string(), line("records.edited", "by").1.to_string());
    let text = std::str::from_utf8(include_bytes!("../definitions.tsv")).unwrap();
    let exchanged = text.replace(&created, "-").replace(&edited, &created).replace("\t-\t", &format!("\t{edited}\t"));
    assert!(matches!(DefinitionTable::read(exchanged.as_bytes()), Err(DefinitionTableError::AnotherTable(_))));
    let table = DefinitionTable::parse(exchanged.as_bytes()).unwrap();
    for new in [&carried(&OLD).store(), &*NEW] {
        assert_eq!(faults(&table, &OLD, new), [Check::NewDefinitionNotAsListed].into());
    }
}

#[test]
fn an_old_definition_of_another_name_than_its_line_s_is_a_fault() {
    let mut old = Events::of(&OLD);
    redefine(old.event(line("records.created", "by").0), BuiltInProperty::Name, "maker");
    let found = faults(&TABLE, &old.store(), &carried(&OLD).store());
    assert_eq!(found, [Check::OldDefinitionNotAsListed].into());
}

#[test]
fn a_new_component_without_the_commons_label_is_a_fault() {
    let quotation = TABLE.component("text.quotation").unwrap().new_id.unwrap();
    let found = faults_after(|new| redefine(new.event(quotation), BuiltInProperty::Label, "text.quotation"));
    assert_eq!(found, [Check::NewDefinitionNotAsListed].into());
}

#[test]
fn a_new_property_of_another_type_is_a_fault() {
    let said = line("text.quotation", "said").1;
    let found = faults_after(|new| redefine(new.event(said), BuiltInProperty::ValueType, "json"));
    assert_eq!(found, [Check::NewDefinitionNotAsListed].into());
}

#[test]
fn a_general_component_that_is_not_as_it_was_minted_is_a_fault() {
    let (component, property) = general("reason");
    let found = faults_after(|new| redefine(new.event(component), BuiltInProperty::Label, "reason"));
    assert_eq!(found, [Check::NewDefinitionNotAsMinted].into());
    let found = faults_after(|new| redefine(new.event(property), BuiltInProperty::Backend, "lww"));
    assert_eq!(found, [Check::NewDefinitionNotAsMinted].into());
}

#[test]
fn each_component_that_fwd_writes_is_missed_though_no_carried_record_is_in_it() {
    let general = ["title", "description", "reason", "criteria", "priority", "labels"].map(|name| general(name).0);
    let listed = [
        "cognition.intention",
        "text.quotation",
        "git.repository",
        "messaging.message",
        "records.created",
        "records.edited",
        "records.closed",
        "records.attribution",
    ];
    for component in general.into_iter().chain(listed.map(commons_component)) {
        let mut new = carried(&OLD);
        new.events.retain(|event| event.id != component);
        let mut findings = Findings::default();
        check_required(&TABLE, &OLD, |_| false, &new.store(), &mut findings);
        let missed: Vec<_> = findings.into_parts().0.into_iter().map(|finding| (finding.check, finding.new)).collect();
        assert_eq!(missed, [(Check::DefinitionMissing, Some(component))]);
    }
}

#[test]
fn a_component_that_no_carried_record_is_in_may_be_missing_with_all_that_is_its() {
    // Nothing is a fragment, and the kinds of edge are records of the old store that are not carried.
    for label in ["text.fragment", "graph.edge_kind"] {
        let lines = TABLE.lines().iter().filter(|line| line.label == label);
        let definitions: BTreeSet<Id> = lines.filter_map(|line| line.new_id).collect();
        assert_eq!(faults_after(|new| new.events.retain(|event| !definitions.contains(&event.id))), [].into());
    }
}

#[test]
fn a_value_under_a_property_that_the_commons_dropped_is_a_fault_though_it_is_cleared() {
    let dropped = TABLE.property("work.task", "hold").unwrap().old_id;
    let mut old = Events::of(&OLD);
    let event = old.events.last_mut().unwrap();
    event.operations.push(Operation::Changes(vec![Entries::from([(Property::Defined(dropped), None)])]));
    assert_eq!(faults(&TABLE, &old.store(), &carried(&OLD).store()), [Check::DroppedPropertyHeld].into());
}

#[test]
fn a_kind_of_edge_in_the_new_store_is_a_fault() {
    let line = TABLE.lines().iter().find(|line| line.name == "serves").unwrap();
    let component = TABLE.component("graph.edge_kind").unwrap().new_id.unwrap();
    for id in [line.new_id.unwrap(), Id([9; 32])] {
        let found = faults_after(|new| {
            let mut edge = creation(id);
            edge.operations.push(Operation::Membership(Component::Defined(component)));
            new.events.push(edge);
        });
        assert_eq!(found, [Check::EdgeKindInNewStore].into());
    }
}

#[test]
fn messages_in_a_store_that_does_not_define_a_record_s_place_are_a_fault() {
    let mut old = Events::of(&OLD);
    let placement = OLD.catalog.labelled("placement").next().unwrap();
    redefine(old.event(placement), BuiltInProperty::Label, "place");
    let found = faults(&TABLE, &old.store(), &carried(&OLD).store());
    assert_eq!(found, [Check::PlacementNotDefined].into());
}
