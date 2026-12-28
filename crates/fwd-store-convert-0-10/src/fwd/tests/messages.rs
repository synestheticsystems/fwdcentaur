//! What becomes of the fixture's messages, and of such as the fixture does not have.

use ankurah::{proto, ComponentId, EntityId};
use ankurah_commons::messaging::Message;
use ankurah_commons::records::{Closed, Created, Edited};

use super::*;
use crate::carry::c8df01cc::shapes::ModelId;
use crate::carry::translation::{CannotCarry, MissingValue, Present};
use crate::fwd::commons::{component, property};
use crate::testing::made_store::{id, number, string};

impl MadeConversion {
    fn component(&self, label: &str) -> EntityId {
        let ModelId::EntityId(old) = self.store.component(label) else { unreachable!() };
        self.conversion.translation.record_ids[&old]
    }

    fn new_id(&self, record: Id32) -> EntityId {
        self.conversion.translation.record_ids[&record]
    }

    /// The components that a message is in from its creation.
    fn four(&self) -> BTreeSet<ComponentId> {
        let four =
            [self.component("message"), self.component("placement"), component::<Message>(), component::<Created>()];
        four.map(ComponentId::EntityId).into()
    }
}

fn of<C: ankurah::core::types::BaseComponent>(name: &str) -> PropertyId {
    PropertyId::EntityId(property::<C>(name))
}

fn is_in(present: &Present, component: EntityId) -> bool {
    present.components.contains(&ComponentId::EntityId(component))
}

/// The components that an event adds its record to.
fn added(event: &proto::Event) -> Vec<ComponentId> {
    event.operations().memberships().map(|proto::Membership::Add(component)| *component).collect()
}

/// The old value of a message's property, as the new store has it.
fn as_new(converted: &MadeConversion, value: Option<&OldValue>) -> Option<Value> {
    value.map(|value| match value {
        OldValue::EntityId(id) => Value::Ref(converted.new_id(*id)),
        OldValue::I64(number) => Value::I64(*number),
        OldValue::String(string) => Value::String(string.clone()),
        other => panic!("{other:?}"),
    })
}

#[test]
fn each_value_of_the_fixtures_messages_is_under_the_property_it_moved_to() {
    let converted = MadeConversion::of(MadeStore::new());
    let fixture = &converted.store.fixture;
    let message = converted.store.component("message");
    let (mut replies, mut edited, mut resolved) = (0, 0, 0);
    let own = |name: &str| converted.property(&format!("message.{name}"));
    let moves = [
        ("project", converted.property("placement.project")),
        ("author", of::<Created>("by")),
        ("created", of::<Created>("created")),
        ("reply_to", of::<Message>("reply_to")),
        ("thread", of::<Message>("thread")),
        ("edited", of::<Edited>("edited")),
        ("edited_by", of::<Edited>("by")),
        ("resolved", of::<Closed>("closed")),
        ("resolved_by", of::<Closed>("by")),
        ("priority", own("priority")),
        ("status", own("status")),
        ("task", own("task")),
        ("anchor", own("anchor")),
        ("scope", own("scope")),
        ("decision", own("decision")),
    ];
    for old in fixture.records.iter().filter(|record| record.memberships.contains(&message)) {
        let record = converted.record(old.id);
        let present = record.present();
        let old_value = |name: &str| old.value(&converted.store.property(&format!("message.{name}")));
        for (name, new) in &moves {
            assert_eq!(present.value(new).cloned(), as_new(&converted, old_value(name)), "{name} of {}", old.id);
        }
        let content = converted.store.property("message.content");
        assert_eq!(present.text(&of::<Message>("content")), old.text(&content).unwrap());

        let mut expected = converted.four();
        assert_eq!(added(&record.events[0].new).into_iter().collect::<BTreeSet<_>>(), expected);
        let is_resolved = old_value("resolved").is_some();
        let outcome = present.value(&of::<Closed>("outcome")).cloned();
        assert_eq!(outcome, is_resolved.then(|| Value::String("resolved".into())));
        for (name, component, count) in [
            ("reply_to", None, &mut replies),
            ("edited", Some(component::<Edited>()), &mut edited),
            ("resolved", Some(component::<Closed>()), &mut resolved),
        ] {
            if old_value(name).is_some() {
                *count += 1;
                expected.extend(component.map(ComponentId::EntityId));
            }
        }
        assert_eq!(present.components, expected);
    }
    assert_eq!((replies, edited, resolved), (3, 2, 1));
    let left_out: Vec<usize> = converted.conversion.translation.met.cleared_before_a_value.values().copied().collect();
    assert_eq!(left_out, [27; 4], "every message was made with none of the four");
}

#[test]
fn a_message_that_was_resolved_and_made_active_again_stays_in_closed_with_nothing_under_it() {
    let mut store = MadeStore::new();
    let principal = store.principal;
    let resolved = [
        ("message.status", string("resolved")),
        ("message.resolved", number(8)),
        ("message.resolved_by", id(principal)),
    ];
    let message = store.message(&[]);
    store.update(message, &[], &resolved);
    let active = [("message.status", string("active")), ("message.resolved", None), ("message.resolved_by", None)];
    store.update(message, &[], &active);
    let converted = MadeConversion::of(store);
    let present = converted.record(message).present();
    assert!(is_in(&present, component::<Closed>()));
    for name in ["closed", "by", "outcome"] {
        assert_eq!(present.value(&of::<Closed>(name)), None);
        let last = &converted.record(message).events[2].new;
        let cleared = last.operations().backend_operations("lww").flat_map(entries_of);
        assert!(cleared.into_iter().any(|entry| entry == (of::<Closed>(name), None)), "{name} is cleared");
    }
    assert_eq!(converted.conversion.made_active_again, 1);
    assert_eq!(converted.conversion.expected.messages.closed, 2, "with the fixture's own");
}

#[test]
fn a_message_that_was_edited_twice_and_one_that_was_edited_with_nobody_named_are_in_edited() {
    let mut store = MadeStore::new();
    let twice = store.message(&[]);
    let editors = [store.principal, store.another("principal", store.principal)];
    for (time, editor) in [8, 9].into_iter().zip(editors) {
        store.update(twice, &[], &[("message.edited", number(time)), ("message.edited_by", id(editor))]);
    }
    let by_nobody = store.message(&[("message.edited", number(8))]);
    let converted = MadeConversion::of(store);
    let record = converted.record(twice);
    let edited = ComponentId::EntityId(component::<Edited>());
    let adds_it: Vec<bool> = record.events.iter().map(|event| added(&event.new).contains(&edited)).collect();
    assert_eq!(adds_it, [false, true, false]);
    let editors = editors.map(|editor| Some(Value::Ref(converted.new_id(editor))));
    let entries = |event: usize| record.events[event].new.operations().backend_operations("lww").flat_map(entries_of);
    let named =
        [1, 2].map(|event| entries(event).find(|(of_it, _)| *of_it == of::<Edited>("by")).and_then(|(_, by)| by));
    assert_eq!(named, editors);
    assert_eq!(record.present().value(&of::<Edited>("edited")), Some(&Value::I64(9)));
    assert_eq!(record.present().value(&of::<Edited>("by")), editors[1].as_ref());

    let present = converted.record(by_nobody).present();
    assert_eq!(present.value(&of::<Edited>("edited")), Some(&Value::I64(8)));
    assert_eq!(present.value(&of::<Edited>("by")), None);
    let mut expected = converted.four();
    expected.insert(edited);
    assert_eq!(present.components, expected);
}

#[test]
fn a_message_that_its_creation_event_edits_and_resolves_is_in_six_components_from_then_on() {
    let mut store = MadeStore::new();
    let principal = store.principal;
    let message = store.message(&[
        ("message.status", string("resolved")),
        ("message.edited", number(8)),
        ("message.edited_by", id(principal)),
        ("message.resolved", number(9)),
        ("message.resolved_by", id(principal)),
    ]);
    let converted = MadeConversion::of(store);
    let record = converted.record(message);
    let added = added(&record.events[0].new);
    let mut expected = converted.four();
    let late = [component::<Edited>(), component::<Closed>()].map(ComponentId::EntityId);
    assert_eq!(added[4..], late, "last of all, and the edit first");
    expected.extend(late);
    assert_eq!(added.into_iter().collect::<BTreeSet<_>>(), expected);
    let present = record.present();
    assert_eq!(present.value(&of::<Closed>("closed")), Some(&Value::I64(9)));
    assert_eq!(present.value(&of::<Closed>("outcome")), Some(&Value::String("resolved".into())));
}

#[test]
fn a_message_whose_status_is_resolved_and_that_has_no_time_is_carried_without_closed_and_listed() {
    let mut store = MadeStore::new();
    let message = store.message(&[("message.status", string("resolved"))]);
    let property = store.property("message.resolved");
    let converted = MadeConversion::of(store);
    assert!(!is_in(&converted.record(message).present(), component::<Closed>()));
    assert_eq!(converted.conversion.translation.met.missing_values, [MissingValue { record: message, property }]);
}

#[test]
fn what_a_message_cannot_say_of_an_edit_or_a_resolving_is_refused() {
    let refused_for = |write: &dyn Fn(&mut MadeStore) -> Id32, is_it: &dyn Fn(&CannotCarry) -> bool| {
        let mut store = MadeStore::new();
        let message = write(&mut store);
        let refusal = store.refusal();
        let Refusal::Carrying(refused) = &refusal else { panic!("{refusal}") };
        assert!(refused.record == message && is_it(&refused.refusal), "{refusal}");
    };
    let principal = |store: &MadeStore| id(store.principal);
    for name in ["message.edited_by", "message.resolved_by"] {
        let by_without_a_time = |store: &mut MadeStore| {
            let principal = principal(store);
            store.message(&[(name, principal)])
        };
        refused_for(&by_without_a_time, &|refusal| matches!(refusal, CannotCarry::NoValueToSayMoreOf { .. }));
    }
    let edit_cleared = |store: &mut MadeStore| {
        let message = store.message(&[("message.edited", number(8))]);
        store.update(message, &[], &[("message.edited", None)]);
        message
    };
    refused_for(&edit_cleared, &|refusal| matches!(refusal, CannotCarry::ValueCleared { .. }));
    let two_first_edits = |store: &mut MadeStore| {
        let message = store.message(&[]);
        let (head, edited) = (store.made.head(&message), store.property("message.edited"));
        let first = store.made.update_after(head.clone(), message, &[], &[(edited, number(8))]);
        let status = store.property("message.status");
        let between = store.made.update_after(head, message, &[], &[(status, string("active"))]);
        assert_ne!(first, between);
        let after = crate::carry::c8df01cc::shapes::Clock(vec![(2, between)]);
        store.made.update_after(after, message, &[], &[(edited, number(9))]);
        message
    };
    refused_for(&two_first_edits, &|refusal| matches!(refusal, CannotCarry::BesideTheFirstValue { .. }));
    let resolved_and_active = |store: &mut MadeStore| store.message(&[("message.resolved", number(8))]);
    refused_for(&resolved_and_active, &|refusal| matches!(refusal, CannotCarry::ValueWithoutItsCondition { .. }));
}
