use std::collections::BTreeSet;

use crate::findings::Check;
use crate::store::{BuiltInComponent, BuiltInProperty, Component, Entries, Id, Operation, Property, Value};
use crate::test_stores::carried::{
    added, carried, entries, faults, faults_after, general, judged, new_property, own_property, partner, text_written,
    Events, OLD, UNMIGRATED,
};

const PARTS: [&str; 3] = ["component", "property", "declaration"];

type Change<'a> = &'a dyn Fn(&mut Events);

fn of_the_mark(part: &str) -> Id {
    added(&format!("the mark's {part}"), Id([0; 32]))
}

/// The checks that do not hold once `change` is made to what a store without the mark was carried over to.
fn faults_with(change: impl FnOnce(&mut Events)) -> BTreeSet<Check> {
    let mut new = carried(&UNMIGRATED);
    change(&mut new);
    faults(&UNMIGRATED, &new.store())
}

fn text(text: &str) -> Option<Value> {
    Some(Value::Text(text.to_owned()))
}

#[test]
fn a_store_that_does_not_define_the_mark_gets_its_three_definitions_and_no_other() {
    let (found, counts, _) = judged(&UNMIGRATED, &carried(&UNMIGRATED).store());
    assert_eq!(found, []);
    assert_eq!(counts["new records without a partner: the definition of the mark"], 3);
    for part in PARTS {
        let id = of_the_mark(part);
        assert!(
            faults_with(|new| new.events.retain(|event| event.id != id)).contains(&Check::MarkNotDefined),
            "{part}"
        );
        assert_eq!(faults_with(|new| new.event(id).timestamp += 1), [Check::AddedAtAnotherTime].into(), "{part}");
    }
}

#[test]
fn a_definition_of_the_mark_that_lacks_a_word_or_says_another_is_a_fault() {
    for (part, property, others) in [
        ("component", BuiltInProperty::Name, [text("Another"), None]),
        ("property", BuiltInProperty::Backend, [text("yrs"), None]),
        ("property", BuiltInProperty::ValueType, [text("json"), None]),
        ("declaration", BuiltInProperty::Optional, [Some(Value::Bool(true)), None]),
    ] {
        let key = Property::BuiltIn(property);
        for other in others {
            let found = faults_with(|new| {
                let was = entries(new.event(of_the_mark(part))).insert(key, other.clone());
                assert!(was.is_some_and(|was| was != other));
            });
            assert_eq!(found, [Check::MarkNotDefined].into(), "{part}: {property:?} {other:?}");
        }
        let found = faults_with(|new| {
            entries(new.event(of_the_mark(part))).remove(&key).unwrap();
        });
        assert_eq!(found, [Check::MarkNotDefined].into(), "{part}: no {property:?}");
    }
}

#[test]
fn a_definition_of_the_mark_that_is_not_found_by_what_it_is_of_is_a_fault() {
    let other = Some(Value::Reference(general("title").0));
    for (part, property, value) in [
        ("component", BuiltInProperty::Label, text("carried")),
        ("property", BuiltInProperty::Name, text("move")),
        ("property", BuiltInProperty::MintedFor, other.clone()),
        ("declaration", BuiltInProperty::Model, other.clone()),
        ("declaration", BuiltInProperty::Property, other),
    ] {
        let found = faults_with(|new| {
            entries(new.event(of_the_mark(part))).insert(Property::BuiltIn(property), value).unwrap();
        });
        let expected = [Check::MarkNotDefined, Check::NewRecordWithoutPartner];
        assert!(found.is_superset(&expected.into()), "{part}: {property:?} {found:?}");
    }
}

#[test]
fn a_definition_of_the_mark_whose_event_does_more_is_a_fault() {
    for part in PARTS {
        let id = of_the_mark(part);
        let more: [(&str, Change<'_>); 6] = [
            ("a value", &|new| {
                entries(new.event(id)).insert(new_property("task", "status"), text("open"));
            }),
            ("a batch", &|new| new.event(id).operations.insert(0, Operation::Changes(vec![Entries::new()]))),
            ("a change", &|new| {
                let Operation::Changes(changes) = &mut new.event(id).operations[0] else { panic!("no change") };
                changes.push(Entries::new());
            }),
            ("a text", &|new| {
                let edit = text_written(general("reason").1, "words");
                new.event(id).operations.push(Operation::Edits(vec![edit]));
            }),
            ("a membership", &|new| {
                let title = Component::Defined(general("title").0);
                new.event(id).operations.push(Operation::Membership(title));
            }),
            ("its membership twice", &|new| {
                let again = new.event(id).operations[1].clone();
                new.event(id).operations.push(again);
            }),
        ];
        for (what, change) in more {
            assert_eq!(faults_with(change), [Check::MarkNotDefined].into(), "{part}: {what}");
        }
    }
}

#[test]
fn a_part_of_the_mark_that_a_second_event_makes_what_it_must_be_is_a_fault() {
    let [component, property] = [BuiltInComponent::Component, BuiltInComponent::Property]
        .map(|kind| Operation::Membership(Component::BuiltIn(kind)));
    let found = faults_with(|new| {
        let id = of_the_mark("component");
        let mut second = new.event_after(id, Entries::new());
        second.operations = vec![component];
        new.events.push(second);
        new.event(id).operations[1] = property;
    });
    assert_eq!(found, [Check::MarkNotDefined, Check::AddedRecordWithSecondEvent].into());
}

#[test]
fn a_property_of_the_mark_can_say_that_it_holds_no_reference_and_no_other_part_can() {
    let target = Property::BuiltIn(BuiltInProperty::TargetModel);
    let with_target = |part: &str, value: Option<Value>| {
        faults_with(|new| {
            entries(new.event(of_the_mark(part))).insert(target, value);
        })
    };
    assert_eq!(with_target("property", None), [].into());
    let of_a_title = Some(Value::Reference(general("title").0));
    assert_eq!(with_target("property", of_a_title), [Check::MarkNotDefined].into());
    for part in ["component", "declaration"] {
        assert_eq!(with_target(part, None), [Check::MarkNotDefined].into(), "{part}");
    }
}

#[test]
fn a_second_definition_of_the_mark_is_a_fault_where_the_old_store_has_one() {
    let ids = PARTS.map(of_the_mark);
    let mark = carried(&UNMIGRATED).events.into_iter().filter(|event| ids.contains(&event.id));
    assert_eq!(faults_after(|new| new.events.extend(mark)), [Check::NewRecordWithoutPartner].into());
}

#[test]
fn a_mark_that_the_old_store_does_not_define_whole_is_a_fault_though_it_is_carried_as_it_is() {
    let mark = OLD.catalog.labelled("migrated").next().unwrap();
    let migration = own_property(&OLD, "migrated", "migration");
    let declaration = OLD.catalog.declaration_of(mark, migration).unwrap();
    let another = Value::Reference(OLD.catalog.labelled("scope").next().unwrap());
    for (part, key, other) in [
        (mark, BuiltInProperty::Name, text("Another")),
        (migration, BuiltInProperty::Backend, text("yrs")),
        (migration, BuiltInProperty::ValueType, text("json")),
        (declaration, BuiltInProperty::Optional, Some(Value::Bool(true))),
        (declaration, BuiltInProperty::Optional, None),
        (declaration, BuiltInProperty::Model, Some(another)),
    ] {
        let mut old = Events::of(&OLD);
        entries(old.event(part)).insert(Property::BuiltIn(key), other.clone()).unwrap();
        let old = old.store();
        assert_eq!(faults(&old, &carried(&old).store()), [Check::MarkNotDefined].into(), "{key:?} {other:?}");
    }

    // Each part with its partner. Without the property the comments of holds have no place for their word either.
    for (part, others) in [(declaration, vec![]), (migration, vec![Check::AddedRecordNotOfItsShape])] {
        let (mut old, mut new) = (Events::of(&OLD), carried(&OLD));
        old.events.retain(|event| event.record != part);
        new.events.retain(|event| event.record != partner(part));
        let found = faults(&old.store(), &new.store());
        assert!(
            found.contains(&Check::MarkNotDefined) && found.is_superset(&others.into_iter().collect()),
            "{found:?}"
        );
    }
}
