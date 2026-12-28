use super::Tally;
use crate::findings::Check;
use crate::store::{
    BuiltInComponent, BuiltInProperty, Component, Entries, Event, Id, Operation, Origin, Property, Value,
};
use crate::test_stores::carried::{
    carried, creation, entries, faults, general, judged, own_property, partner, record, text_written, Events, OLD,
    TABLE,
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

/// The definition by which a property's one component declares it.
fn declaration_of(property: Id) -> Id {
    let mut declarations = OLD.catalog.declarations.iter();
    *declarations.find(|(_, declaration)| declaration.property == Some(property)).unwrap().0
}

#[test]
fn a_moved_definition_whose_one_event_holds_more_than_the_definition_is_a_fault() {
    let title = own_property(&OLD, "task", "title");
    let declaration = declaration_of(title);
    let status = Property::Defined(own_property(&OLD, "task", "status"));
    let what = own_property(&OLD, "task", "what");
    let task = Component::Defined(OLD.catalog.labelled("task").next().unwrap());
    let another_name = (BuiltInProperty::Name, Value::Text("heading".to_owned()));
    let optional = (BuiltInProperty::Optional, Value::Bool(true));
    for (definition, (key, before)) in [(title, another_name), (declaration, optional)] {
        let mut with_a_value = Events::of(&OLD);
        assert!(entries(with_a_value.event(definition)).insert(status, None).is_none());
        let mut with_a_text = Events::of(&OLD);
        let edit = Operation::Edits(vec![text_written(what, "Mend the rail")]);
        with_a_text.event(definition).operations.push(edit);
        // Of two values under one key the first is nowhere but in the event.
        let mut with_a_value_before = Events::of(&OLD);
        let change = Operation::Changes(vec![[(Property::BuiltIn(key), Some(before))].into()]);
        with_a_value_before.event(definition).operations.insert(0, change);
        let mut with_a_component = Events::of(&OLD);
        with_a_component.event(definition).operations.push(Operation::Membership(task));
        for (more, old) in [
            ("a value", with_a_value),
            ("a text", with_a_text),
            ("a value before", with_a_value_before),
            ("a component", with_a_component),
        ] {
            let found = faults(&old.store(), &carried(&OLD).store());
            assert_eq!(found, [Check::RecordNotCarriedHoldsMore].into(), "{more} in {definition}");
        }
    }
}

#[test]
fn a_declaration_of_a_moved_property_by_another_component_must_be_carried_and_name_what_that_is_now() {
    let title = own_property(&OLD, "task", "title");
    let scope = OLD.catalog.labelled("scope").next().unwrap();
    let mut old = Events::of(&OLD);
    let mut second = Event { operations: old.event(declaration_of(title)).operations.clone(), ..creation(Id([9; 32])) };
    entries(&mut second).insert(Property::BuiltIn(BuiltInProperty::Model), Some(Value::Reference(scope)));
    let id = second.id;
    old.events.push(second);
    let old = old.store();
    // It names the property by what that is now, which no partner of the definition says.
    assert_eq!(faults(&old, &carried(&old).store()), [].into());
    let mut names_another = carried(&old);
    entries(names_another.event(partner(id)))
        .insert(Property::BuiltIn(BuiltInProperty::Property), Some(Value::Reference(general("reason").1)));
    assert_eq!(faults(&old, &names_another.store()), [Check::ReferenceDiffers].into());
    let found = faults(&old, &carried(&OLD).store());
    assert_eq!(found, [Check::OldRecordWithoutPartner, Check::OldEventWithoutPartner].into());
}

#[test]
fn what_should_have_a_partner_and_has_none_is_not_counted_as_carried() {
    let board = record("Draw and hang the north pier's board");
    let events: Vec<Id> = OLD.events_of(&OLD.records[&board]).map(|event| event.id).collect();
    let latest = *events.last().unwrap();
    let tally = |records, events| Tally { records, events };
    let missing = [(1, &events[..], "the task"), (0, &[latest][..], "its latest event")];
    let whole = judged(&OLD, &carried(&OLD).store()).2.account;
    assert_eq!(whole.lines().count(), 6);
    for (records, events, what) in missing {
        let mut new = carried(&OLD);
        new.events.retain(|event| !events.iter().any(|old| partner(*old) == event.id));
        let account = judged(&OLD, &new.store()).2.account;
        let without = tally(records, events.len() as u64);
        let carried = tally(whole.carried.records - without.records, whole.carried.events - without.events);
        let lines: Vec<(String, Tally)> = account.lines().collect();
        assert_eq!(lines[0], ("carried".to_owned(), carried), "{what}");
        assert!(lines.contains(&("without a partner".to_owned(), without)), "{what}: {lines:?}");
        assert_eq!(account.not_carried, whole.not_carried, "{what}");
    }
}
