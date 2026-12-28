use std::collections::BTreeSet;

use crate::findings::Check;
use crate::store::{Entries, Id, Operation, Property, TextChange, Value};
use crate::test_stores::carried::{
    carried, faults, faults_after, general, own_property, partner, record, rewrite, Events, OLD,
};

fn description() -> Property {
    Property::Defined(own_property(&OLD, "cognition.intention", "description"))
}

/// The old events that set the description of the intention called `title`, in their order.
fn settings(title: &str) -> Vec<Id> {
    let intention = &OLD.records[&record(title)];
    let sets = |property: &Property| *property == description();
    OLD.events_of(intention).filter(|event| event.entries().any(|(p, _)| sets(p))).map(|event| event.id).collect()
}

#[test]
fn a_description_that_says_something_else_is_a_fault() {
    let [set] = settings("A board survives a storm")[..] else { panic!("it was set more than once") };
    let found = faults_after(|new| {
        let edit = rewrite(&yrs::Doc::with_client_id(1), "Something else").unwrap();
        let operations = &mut new.event(partner(set)).operations;
        *operations.iter_mut().find(|operation| matches!(operation, Operation::Edits(_))).unwrap() =
            Operation::Edits(vec![edit]);
    });
    assert_eq!(found, [Check::DescriptionDiffers, Check::PresentTextDiffers].into());
}

#[test]
fn a_description_that_an_event_in_between_left_otherwise_is_a_fault_though_the_last_is_right() {
    let settings = settings("Boards are clean enough to read");
    assert!(settings.len() > 1);
    let last = OLD.event(*settings.last().unwrap()).unwrap();
    let text = last.entries().find(|(property, _)| **property == description()).unwrap().1.clone();
    let text = text.as_ref().and_then(Value::as_text).unwrap().to_owned();
    let found = faults_after(|new| {
        let document = yrs::Doc::with_client_id(1);
        for (at, event) in settings.iter().enumerate() {
            let says = if at + 1 == settings.len() { text.clone() } else { format!("Something else {at}") };
            let edit = rewrite(&document, &says).unwrap();
            for operation in &mut new.event(partner(*event)).operations {
                if let Operation::Edits(edits) = operation {
                    *edits = vec![edit.clone()];
                }
            }
        }
    });
    assert_eq!(found, [Check::DescriptionDiffers].into());
}

#[test]
fn a_description_set_twice_in_one_event_is_a_fault_whatever_it_became() {
    let set = settings("A board survives a storm")[0];
    let mut old = Events::of(&OLD);
    let again = Entries::from([(description(), Some(Value::Text("Again".to_owned())))]);
    old.event(set).operations.push(Operation::Changes(vec![again]));
    let found = faults(&old.store(), &carried(&OLD).store());
    assert!(found.contains(&Check::DescriptionSetTwice), "{found:?}");
}

#[test]
fn a_description_set_beside_an_edit_of_a_text_is_a_fault_whatever_it_became() {
    let set = settings("A board survives a storm")[0];
    let mut old = Events::of(&OLD);
    let key = own_property(&OLD, "task", "why").to_string();
    let edit = rewrite(&yrs::Doc::with_client_id(7), "Because").unwrap();
    let mut bytes = edit.bytes;
    let now = general("description").1.to_string();
    let at = bytes.windows(now.len()).position(|window| window == now.as_bytes()).unwrap();
    bytes[at..at + key.len()].copy_from_slice(key.as_bytes());
    old.event(set).operations.push(Operation::Edits(vec![TextChange::read(bytes).unwrap()]));
    let found = faults(&old.store(), &carried(&OLD).store());
    assert!(found.contains(&Check::DescriptionSetTwice), "{found:?}");
}

/// The checks that do not hold for a store carried by the rules, whose intention "A board survives a storm" has
/// these events after its last: each an id, the ids it follows, where it does not follow that last one, and what
/// it sets.
fn faults_with_events(events: &[(u8, &[u8], Property, &str)]) -> BTreeSet<Check> {
    let last = OLD.events_of(&OLD.records[&record("A board survives a storm")]).last().unwrap().id;
    let mut old = Events::of(&OLD);
    for (id, parents, property, text) in events {
        let id = Id([*id; 32]);
        let mut event = old.event_after(last, Entries::from([(*property, Some(Value::Text((*text).to_owned())))]));
        (event.id, event.hash, event.nonce) = (id, id, id.0);
        if !parents.is_empty() {
            let parents = parents.iter().map(|parent| Id([*parent; 32]));
            event.parents = parents.map(|parent| (old.event(parent).generation(), parent)).collect();
        }
        old.events.push(event);
    }
    let old = old.store();
    faults(&old, &carried(&old).store())
}

#[test]
fn a_description_set_on_two_branches_is_a_fault_at_whatever_generations_and_ids() {
    let title = Property::Defined(own_property(&OLD, "cognition.intention", "title"));
    for (events, at) in [
        (&[(4, &[][..], description(), "It held"), (6, &[], description(), "It broke")][..], "the lower id first"),
        (&[(6, &[], description(), "It held"), (4, &[], description(), "It broke")], "the higher id first"),
        (
            &[(4, &[], description(), "It held"), (5, &[], title, "The board"), (6, &[5], description(), "It broke")],
            "one a generation later",
        ),
    ] {
        assert_eq!(faults_with_events(events), [Check::DescriptionSetOnTwoBranches].into(), "{at}");
    }
}

#[test]
fn a_description_set_again_after_a_branch_that_set_something_else_is_no_fault() {
    let title = Property::Defined(own_property(&OLD, "cognition.intention", "title"));
    // Whichever of the two that the last event follows is the one that set it.
    for (sets, beside) in [(4, 5), (5, 4)] {
        let events: &[(u8, &[u8], Property, &str)] = &[
            (sets, &[], description(), "It held"),
            (beside, &[], title, "The board"),
            (6, &[4, 5], description(), "It held again"),
        ];
        assert_eq!(faults_with_events(events), [].into(), "{sets} sets it");
    }
}

#[test]
fn a_description_cleared_while_it_is_empty_leaves_nothing_of_an_event_that_did_only_that() {
    let intention = &OLD.records[&record("The rail is painted")];
    let last = OLD.events_of(intention).last().unwrap();
    let mut event = last.clone();
    event.id = Id([9; 32]);
    event.nonce = [9; 32];
    event.origin = crate::store::Origin::Update;
    event.parents = vec![(last.generation(), last.id)];
    event.operations = vec![Operation::Changes(vec![Entries::from([(description(), None)])])];
    let mut old = Events::of(&OLD);
    old.events.push(event);
    let old = old.store();
    assert_eq!(faults(&old, &carried(&old).store()), [Check::EventLeftWithNothing].into());
}
