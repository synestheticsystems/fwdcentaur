use std::collections::BTreeMap;

use super::*;
use crate::carry::change::entries_of;
use crate::carry::translation::Present;
use crate::fwd::added::tests::form;
use crate::fwd::former::own::Own;
use crate::testing::converted::{FIXTURE, UNMARKED};

#[test]
fn the_definitions_are_made_as_a_node_makes_them_where_the_catalog_has_none() {
    let [component, property, declaration] = &UNMARKED.conversion.added.definitions[..] else { panic!("not three") };
    let string = |string: &str| Some(Value::String(string.into()));
    let reference = |to: &Event| Some(Value::Ref(to.entity_id));
    use SystemProperty::*;
    let expected = [
        (component, SystemComponent::Model, vec![(Label, string("migrated")), (Name, string("Migrated"))]),
        (
            property,
            SystemComponent::Property,
            vec![
                (Name, string("migration")),
                (MintedFor, reference(component)),
                (Backend, string("lww")),
                (ValueType, string("string")),
                (TargetModel, None),
            ],
        ),
        (
            declaration,
            SystemComponent::ModelProperty,
            vec![(Model, reference(component)), (Property, reference(property)), (Optional, Some(Value::Bool(false)))],
        ),
    ];
    for (event, of, entries) in expected {
        let written: Vec<_> = event.operations().backend_operations("lww").map(entries_of).collect();
        let entries = entries.into_iter().map(|(property, value)| (PropertyId::System(property), value));
        assert_eq!(written, [entries.collect::<BTreeMap<_, _>>()]);
        assert_eq!(Present::of([event]).components, [ComponentId::System(of)].into());
    }
}

/// Those that a node made of the same component stand in the other folder.
#[test]
fn the_definitions_have_the_form_of_those_that_a_node_made_of_it() {
    let own = Own::of(&FIXTURE.old.catalog).unwrap();
    let declaration = own.declaration(MIGRATED, MIGRATION).unwrap();
    let node_made = [declaration.model, declaration.property, declaration.id];
    for (old, made) in node_made.iter().zip(&UNMARKED.conversion.added.definitions) {
        let carried = FIXTURE.conversion.translation.records.iter().find(|record| record.old == *old).unwrap();
        assert_eq!(form(made), form(&carried.events[0].new));
    }
}

#[test]
fn a_store_that_has_the_component_keeps_it_and_none_is_made() {
    let added = &FIXTURE.conversion.added;
    assert!(added.definitions.is_empty());
    let mark = FIXTURE.own(MIGRATED);
    assert!(added.in_order.iter().all(|comment| Present::of([comment]).components.contains(&mark)));
}
