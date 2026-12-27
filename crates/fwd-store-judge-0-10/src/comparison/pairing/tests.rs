use crate::findings::Check;
use crate::store::{Id, Origin};
use crate::test_stores::carried::{carried, faults, faults_after, partner, record, Events, OLD};

/// Two later events of the task that was edited most, one after the other.
fn two_updates() -> (Id, Id) {
    let task = &OLD.records[&record("Draw and hang the north pier's board")];
    let updates: Vec<Id> = OLD.events_of(task).filter(|event| !event.is_creation()).map(|event| event.id).collect();
    (updates[0], updates[1])
}

#[test]
fn two_new_events_with_one_nonce_are_a_fault() {
    let (first, second) = two_updates();
    let found = faults_after(|new| {
        let nonce = new.event(partner(first)).nonce;
        new.event(partner(second)).nonce = nonce;
    });
    assert!(found.contains(&Check::NewNonceShared), "{found:?}");
}

#[test]
fn two_old_events_with_one_nonce_are_a_fault() {
    let (first, second) = two_updates();
    let mut old = Events::of(&OLD);
    let nonce = old.event(first).nonce;
    old.event(second).nonce = nonce;
    let found = faults(&old.store(), &carried(&OLD).store());
    assert!(found.contains(&Check::OldNonceShared), "{found:?}");
}

#[test]
fn an_update_made_a_creation_event_is_a_fault() {
    let update = partner(two_updates().0);
    let found = faults_after(|new| new.event(update).origin = Origin::Creation { root: None });
    assert_eq!(found, [Check::PartnersOfDifferentKinds].into());
}

#[test]
fn an_event_at_another_time_is_a_fault() {
    let update = partner(two_updates().0);
    let found = faults_after(|new| new.event(update).timestamp += 1);
    assert_eq!(found, [Check::TimestampsDiffer].into());
}

#[test]
fn an_event_given_to_another_record_is_a_fault() {
    let update = partner(two_updates().0);
    let other = partner(record("Sweep the pier"));
    let found = faults_after(|new| new.event(update).record = other);
    assert!(found.contains(&Check::RecordsNotPartners), "{found:?}");
}

#[test]
fn an_event_with_another_parent_is_a_fault() {
    let (first, second) = two_updates();
    let before = OLD.event(first).unwrap().parents[0].1;
    let found = faults_after(|new| new.event(partner(second)).parents = vec![(1, partner(before))]);
    assert!(found.contains(&Check::ParentsNotPartners), "{found:?}");
}

#[test]
fn an_event_that_is_gone_is_a_fault() {
    let last = {
        let task = &OLD.records[&record("Draw and hang the north pier's board")];
        OLD.events_of(task).last().unwrap().id
    };
    let found = faults_after(|new| new.events.retain(|event| event.id != partner(last)));
    assert!(found.is_superset(&[Check::NumberOfEventsDiffers, Check::OldEventWithoutPartner].into()), "{found:?}");
}
