use crate::carried::{carried, creation, faults_after, general, judged, partner, OLD};
use crate::findings::{Check, Finding};
use crate::store::{Component, Entries, Id, Operation, Origin};

#[test]
fn the_fixture_carried_over_by_the_rules_has_no_fault_and_its_known_counts() {
    let (found, counts, comparison) = judged(&OLD, &carried(&OLD).store());
    assert_eq!(found, Vec::<Finding>::new());
    for (what, number) in [
        ("old records: carried", 482),
        ("old records: system root", 1),
        ("old records: minted definition", 209),
        ("old records: minted kind of edge", 20),
        ("old records: moved definition", 16),
        ("old records: undone session record", 1),
        ("old events: carried", 679),
        ("old events: undone session record", 3),
        ("pairs of records", 482),
        ("pairs of events", 679),
        ("entries under a task's hold", 41),
        ("references to records that the old store does not hold", 1),
        ("strings of an id's shape that name no old record: notification.originator", 1),
        ("new records without a partner: definitions of the Commons' mint", 201),
    ] {
        assert_eq!(counts.get(what), Some(&number), "{what}");
    }
    let accounted = |of: &str| -> u64 {
        counts.iter().filter(|(what, _)| what.starts_with(&format!("old {of}: "))).map(|(_, number)| number).sum()
    };
    assert_eq!((accounted("records"), accounted("events")), (729, 928));
    let [reference] = &comparison.absent_references[..] else { panic!("{:?}", comparison.absent_references) };
    assert_eq!((reference.property.as_str(), reference.known_by_a_former_id), ("relation.to_id", true));
    assert!(comparison.row_order.iter().all(|order| order.out_of_place.is_empty()));
}

#[test]
fn a_new_record_that_no_old_one_became_is_a_fault() {
    let found = faults_after(|new| {
        let notification = OLD.catalog.labelled("notification").next().unwrap();
        let mut event = creation(Id([9; 32]));
        event.operations.push(Operation::Membership(Component::Defined(partner(notification))));
        new.events.push(event);
    });
    assert_eq!(found, [Check::NewRecordWithoutPartner].into());
}

#[test]
fn a_minted_definition_put_right_by_a_second_event_is_a_fault() {
    let found = faults_after(|new| {
        let title = general("title").0;
        let mut second = creation(Id([9; 32]));
        second.record = title;
        second.origin = Origin::Update;
        second.parents = vec![(1, title)];
        second.operations.push(Operation::Changes(vec![Entries::new()]));
        new.events.push(second);
    });
    assert_eq!(found, [Check::AddedRecordWithSecondEvent].into());
}
