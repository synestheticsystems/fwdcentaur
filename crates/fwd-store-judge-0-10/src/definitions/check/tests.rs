use std::collections::BTreeSet;

use super::{check_lines, check_required};
use crate::definitions::general::GeneralComponent;
use crate::definitions::{DefinitionTable, DefinitionTableError, Kind, Line, GENERAL};
use crate::findings::{Check, Findings};
use crate::store::{BuiltInProperty, Component, Entries, Event, Id, Operation, Property, Store, Value};
use crate::test_stores::carried::{
    carried, commons, commons_component, creation, entries, general, own_property, record, text_written, Events, OLD,
    TABLE,
};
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

fn faults_after_in_old(change: impl FnOnce(&mut Events)) -> BTreeSet<Check> {
    let mut old = Events::of(&OLD);
    change(&mut old);
    faults(&TABLE, &old.store(), &carried(&OLD).store())
}

/// Has the definition say another thing under a property that it says something under.
fn redefine(events: &mut Events, definition: Id, property: BuiltInProperty, value: &Value) {
    let was = entries(events.event(definition)).insert(Property::BuiltIn(property), Some(value.clone()));
    assert!(was.is_some_and(|was| was.as_ref() != Some(value)), "{property:?}");
}

fn text(text: &str) -> Value {
    Value::Text(text.to_owned())
}

/// The line of a component's definition, of a property of it or of its declaration of that property.
fn line(kind: Kind, label: &str, name: &str) -> &'static Line {
    let is_it =
        |line: &&Line| line.kind == kind && line.label == label && (kind == Kind::Component || line.name == name);
    TABLE.lines().iter().find(is_it).unwrap()
}

/// What a definition of a quotation, or of what somebody said in one, says of itself, each with something else that
/// another definition of the same catalog says.
fn said_otherwise(id: impl Fn(&Line) -> Id) -> Vec<(Id, BuiltInProperty, Value)> {
    let of_a_quotation = |kind| id(line(kind, "text.quotation", "said"));
    let created = Value::Reference(id(line(Kind::Component, "records.created", "")));
    let by = Value::Reference(id(line(Kind::Property, "records.created", "by")));
    let (component, property) = (of_a_quotation(Kind::Component), of_a_quotation(Kind::Property));
    let declaration = of_a_quotation(Kind::Declaration);
    vec![
        (component, BuiltInProperty::Label, text("text.quote")),
        (component, BuiltInProperty::Name, text("Quote")),
        (property, BuiltInProperty::Name, text("told")),
        (property, BuiltInProperty::MintedFor, created.clone()),
        (declaration, BuiltInProperty::Model, created),
        (declaration, BuiltInProperty::Property, by),
    ]
}

#[test]
fn two_properties_of_one_name_exchanged_in_the_table_are_a_fault() {
    let [created, edited] = ["records.created", "records.edited"].map(|label| commons(label, "by").to_string());
    let text = std::str::from_utf8(include_bytes!("../definitions.tsv")).unwrap();
    let exchanged = text.replace(&created, "-").replace(&edited, &created).replace("\t-\t", &format!("\t{edited}\t"));
    assert!(matches!(DefinitionTable::read(exchanged.as_bytes()), Err(DefinitionTableError::AnotherTable(_))));
    let table = DefinitionTable::parse(exchanged.as_bytes()).unwrap();
    for new in [&carried(&OLD).store(), &*NEW] {
        assert_eq!(faults(&table, &OLD, new), [Check::NewDefinitionNotAsListed].into());
    }
}

#[test]
fn an_old_definition_that_does_not_say_what_its_line_does_is_a_fault() {
    for (definition, property, value) in said_otherwise(|line| line.old_id) {
        let found = faults_after_in_old(|old| redefine(old, definition, property, &value));
        assert_eq!(found, [Check::OldDefinitionNotAsListed].into(), "{property:?}: {value:?}");
    }
}

#[test]
fn an_old_kind_of_edge_that_is_not_what_its_line_says_is_a_fault() {
    let edge = line(Kind::Edge, "graph.edge_kind", "serves").old_id;
    let name = Property::Defined(line(Kind::Property, "graph.edge_kind", "name").old_id);
    let of_another_name = faults_after_in_old(|old| {
        entries(old.event(edge)).insert(name, Some(text("helps"))).unwrap();
    });
    assert_eq!(of_another_name, [Check::OldDefinitionNotAsListed].into());
    let component = Component::Defined(line(Kind::Component, "graph.edge_kind", "").old_id);
    let out = faults_after_in_old(|old| old.take_out(edge, component));
    assert_eq!(out, [Check::OldDefinitionNotAsListed].into());
}

#[test]
fn a_new_definition_that_does_not_say_what_its_line_and_the_old_one_do_is_a_fault() {
    let property = commons("text.quotation", "said");
    let of_another_kind =
        [(property, BuiltInProperty::Backend, text("yrs")), (property, BuiltInProperty::ValueType, text("json"))];
    for (definition, property, value) in said_otherwise(|line| line.new_id.unwrap()).into_iter().chain(of_another_kind)
    {
        let found = faults_after(|new| redefine(new, definition, property, &value));
        assert_eq!(found, [Check::NewDefinitionNotAsListed].into(), "{property:?}: {value:?}");
    }
    let quotation = commons_component("text.quotation");
    let without_the_prefix =
        faults_after(|new| redefine(new, quotation, BuiltInProperty::Label, &text("text.quotation")));
    assert_eq!(without_the_prefix, [Check::NewDefinitionNotAsListed].into());
}

/// The general component of a reason, which no line of the table is of.
fn reason() -> &'static GeneralComponent {
    GENERAL.iter().find(|general| general.name == "reason").unwrap()
}

#[test]
fn a_general_component_that_is_not_as_it_was_minted_is_a_fault() {
    let title = general("title");
    for (definition, property, value) in [
        (reason().component, BuiltInProperty::Label, text("reason")),
        (reason().property, BuiltInProperty::Name, text("cause")),
        (reason().property, BuiltInProperty::MintedFor, Value::Reference(title.0)),
        (reason().property, BuiltInProperty::Backend, text("lww")),
        (reason().property, BuiltInProperty::ValueType, text("json")),
        (reason().declaration, BuiltInProperty::Model, Value::Reference(title.0)),
        (reason().declaration, BuiltInProperty::Property, Value::Reference(title.1)),
    ] {
        let found = faults_after(|new| redefine(new, definition, property, &value));
        assert_eq!(found, [Check::NewDefinitionNotAsMinted].into(), "{property:?}: {value:?}");
    }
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
fn a_property_or_a_declaration_of_a_component_that_is_asked_for_is_missed_too() {
    let said = |kind| line(kind, "text.quotation", "said").new_id.unwrap();
    for gone in [said(Kind::Property), said(Kind::Declaration), reason().property, reason().declaration] {
        let found = faults_after(|new| new.events.retain(|event| event.id != gone));
        assert_eq!(found, [Check::DefinitionMissing].into(), "{gone}");
    }
}

#[test]
fn a_component_that_a_carried_record_is_in_is_asked_for_beside_those_that_fwd_writes() {
    let fragment = Component::Defined(line(Kind::Component, "text.fragment", "").old_id);
    let mut old = Events::of(&OLD);
    old.event(record("Sweep the pier")).operations.push(Operation::Membership(fragment));
    let old = old.store();
    assert_eq!(faults(&TABLE, &old, &carried(&old).store()), [].into());
    for gone in TABLE.lines().iter().filter(|line| line.label == "text.fragment" && line.kind != Kind::Component) {
        let mut new = carried(&old);
        new.events.retain(|event| Some(event.id) != gone.new_id);
        let found = faults(&TABLE, &old, &new.store());
        assert_eq!(found, [Check::DefinitionMissing].into(), "{:?} {}", gone.kind, gone.name);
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
fn a_second_property_of_one_name_in_a_component_of_fwds_own_is_a_fault_though_nothing_declares_it() {
    let mut old = Events::of(&OLD);
    let title = old.event(own_property(&OLD, "task", "title")).clone();
    old.events.push(Event { id: Id([9; 32]), hash: Id([9; 32]), record: Id([9; 32]), ..title });
    let old = old.store();
    assert_eq!(faults(&TABLE, &old, &carried(&old).store()), [Check::NameOfTwoProperties].into());
}

#[test]
fn a_second_property_of_one_name_in_a_component_of_the_commons_is_no_fault_of_its_name() {
    let mut old = Events::of(&OLD);
    let said = old.event(line(Kind::Property, "text.quotation", "said").old_id).clone();
    old.events.push(Event { id: Id([9; 32]), hash: Id([9; 32]), record: Id([9; 32]), ..said });
    let old = old.store();
    assert_eq!(faults(&TABLE, &old, &carried(&old).store()), [].into());
}

#[test]
fn a_value_under_a_property_that_the_commons_dropped_is_a_fault_though_it_is_cleared() {
    let dropped = TABLE.property("work.task", "hold").unwrap().old_id;
    let found = faults_after_in_old(|old| {
        let event = old.events.last_mut().unwrap();
        event.operations.push(Operation::Changes(vec![Entries::from([(Property::Defined(dropped), None)])]));
    });
    assert_eq!(found, [Check::DroppedPropertyHeld].into());
}

#[test]
fn a_text_under_a_property_that_the_commons_dropped_is_a_fault_in_an_event_and_in_a_state() {
    let dropped = line(Kind::Property, "work.task", "what").old_id;
    let task = record("Sweep the pier");
    // In the event alone: a later edit can take the text away.
    let mut old = Events::of(&OLD);
    old.event(task).operations.push(Operation::Edits(vec![text_written(dropped, "words")]));
    let mut in_the_event = old.store();
    let state = in_the_event.records.get_mut(&task).unwrap().state.as_mut().unwrap();
    state.texts.remove(&dropped).unwrap();
    let mut in_the_state = Events::of(&OLD).store();
    let state = in_the_state.records.get_mut(&task).unwrap().state.as_mut().unwrap();
    state.texts.insert(dropped, "words".to_owned());
    for old in [in_the_event, in_the_state] {
        assert_eq!(faults(&TABLE, &old, &carried(&OLD).store()), [Check::DroppedPropertyHeld].into());
    }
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
    let placement = OLD.catalog.labelled("placement").next().unwrap();
    let found = faults_after_in_old(|old| redefine(old, placement, BuiltInProperty::Label, &text("place")));
    assert_eq!(found, [Check::PlacementNotDefined].into());
}
