use crate::findings::Check;
use crate::store::{BuiltInComponent, Component, Entries, Event, Id, Operation, Origin, Property};
use crate::test_stores::carried::{
    carried, creation, entries, faults, own_property, record, text_written, Events, OLD, TABLE,
};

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

/// The property that says a conversation was undone.
fn undone() -> Property {
    Property::Defined(own_property(&OLD, "sessionconversation", "undone"))
}

/// The fixture's record of a conversation that was undone.
fn undone_conversation() -> Id {
    *OLD.records.iter().find(|(_, record)| record.value(undone()).is_some()).unwrap().0
}

#[test]
fn an_undone_conversation_that_holds_what_is_no_conversation_s_is_a_fault() {
    let conversation = undone_conversation();
    let latest = OLD.events_of(&OLD.records[&conversation]).last().unwrap().id;
    let task = Component::Defined(OLD.catalog.labelled("task").next().unwrap());
    let status = Property::Defined(own_property(&OLD, "task", "status"));
    let what = own_property(&OLD, "task", "what");
    type Adds<'a> = &'a dyn Fn(&mut Events);
    let more: [(&str, Adds<'_>); 3] = [
        ("a component", &|old| old.event(conversation).operations.push(Operation::Membership(task))),
        // One that is cleared is a word of its history all the same.
        ("a value", &|old| assert!(entries(old.event(latest)).insert(status, None).is_none())),
        ("a text", &|old| {
            old.event(latest).operations.push(Operation::Edits(vec![text_written(what, "Mend the rail")]));
        }),
    ];
    for (more, add) in more {
        let mut old = Events::of(&OLD);
        add(&mut old);
        let found = faults(&old.store(), &carried(&OLD).store());
        assert_eq!(found, [Check::RecordNotCarriedHoldsMore].into(), "{more}");
    }
}

#[test]
fn a_task_that_says_it_was_undone_and_is_no_conversation_must_be_carried() {
    let when = OLD.records[&undone_conversation()].value(undone()).cloned();
    let mut old = Events::of(&OLD);
    entries(old.event(record("Sweep the pier"))).insert(undone(), when);
    let old = old.store();
    assert_eq!(faults(&old, &carried(&old).store()), [].into());
    let found = faults(&old, &carried(&OLD).store());
    assert_eq!(found, [Check::EntryMissing, Check::PresentValueMissing].into());
}
