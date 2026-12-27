//! One record of the new store out of a component that fwd reads its kind by, in its events, its state and the
//! tables alike.

use super::new_component;
use crate::findings::Check;
use crate::store::{Component, Id, Operation};
use crate::test_stores::carried::{commons_component, creation, general, record, OLD};
use crate::test_stores::pair_of_folders::{became, faults_after};

/// The first old record, by its id, that is in the component with this old label.
fn one_in(label: &str) -> Id {
    let component = Component::Defined(OLD.catalog.labelled(label).next().unwrap());
    *OLD.records.iter().find(|(_, record)| record.components.contains(&component)).unwrap().0
}

#[test]
fn a_record_out_of_a_component_that_its_kind_is_read_by_is_a_fault() {
    let message = one_in("message");
    for (old, component) in [
        (record("Sweep the pier"), Component::Defined(general("reason").0)),
        (record("A board survives a storm"), Component::Defined(general("description").0)),
        (one_in("scope"), Component::Defined(general("title").0)),
        (one_in("decision"), Component::Defined(general("title").0)),
        (one_in("text.quotation"), Component::Defined(commons_component("records.created"))),
        (message, new_component("message")),
        (message, new_component("placement")),
        (message, Component::Defined(commons_component("messaging.message"))),
        (message, Component::Defined(commons_component("records.created"))),
    ] {
        let found = faults_after(|new| new.take_out(became(old), component));
        let expected = [Check::MembershipsDiffer, Check::ComponentsDiffer, Check::NotInEveryComponentOfItsKind];
        assert_eq!(found, expected.into(), "{old} {component:?}");
    }
}

#[test]
fn a_record_that_is_placed_and_is_of_no_kind_that_is_placed_is_a_fault() {
    let found = faults_after(|new| {
        let mut event = creation(Id([9; 32]));
        event.operations.push(Operation::Membership(new_component("placement")));
        new.events.push(event);
    });
    assert_eq!(found, [Check::NewRecordWithoutPartner, Check::NotInEveryComponentOfItsKind].into());
}
