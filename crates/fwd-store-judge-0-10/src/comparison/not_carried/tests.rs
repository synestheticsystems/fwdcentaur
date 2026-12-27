use crate::findings::Check;
use crate::store::{BuiltInComponent, Component, Entries, Event, Id, Operation, Origin};
use crate::test_stores::carried::{carried, creation, faults, Events, OLD, TABLE};

/// One more event on `record`, which changes nothing.
fn second_event(record: Id) -> Event {
    let mut event = creation(Id([9; 32]));
    event.record = record;
    event.origin = Origin::Update;
    event.parents = vec![(1, record)];
    event.operations.push(Operation::Changes(vec![Entries::new()]));
    event
}

#[test]
fn a_kind_of_edge_that_is_in_a_second_component_is_a_fault() {
    let edge = TABLE.lines().iter().find(|line| line.name == "serves").unwrap().old_id;
    let mut old = Events::of(&OLD);
    let quotation = TABLE.component("text.quotation").unwrap().old_id;
    old.event(edge).operations.push(Operation::Membership(Component::Defined(quotation)));
    assert_eq!(faults(&old.store(), &carried(&OLD).store()), [Check::RecordNotCarriedHoldsMore].into());
}

#[test]
fn a_system_root_that_holds_more_than_a_root_or_was_made_in_a_system_must_be_carried() {
    let system = Component::BuiltIn(BuiltInComponent::System);
    let root = *OLD.records.iter().find(|(_, record)| record.components.contains(&system)).unwrap().0;
    let mut with_a_second_event = Events::of(&OLD);
    with_a_second_event.events.push(second_event(root));
    let mut made_in_another_system = Events::of(&OLD);
    made_in_another_system.event(root).origin = Origin::Creation { root: Some(Id([7; 32])) };
    for old in [with_a_second_event, made_in_another_system] {
        let found = faults(&old.store(), &carried(&OLD).store());
        assert_eq!(found, [Check::OldRecordWithoutPartner, Check::OldEventWithoutPartner].into());
    }
}
