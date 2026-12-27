use super::not_carried::{Account, Reason, Tally};
use crate::findings::Finding;
use crate::test_stores::carried::{carried, judged, OLD};

#[test]
fn the_fixture_carried_over_by_the_rules_has_no_fault_and_its_known_counts() {
    let (found, counts, comparison) = judged(&OLD, &carried(&OLD).store());
    assert_eq!(found, Vec::<Finding>::new());
    for (what, number) in [
        ("pairs of records", 462),
        ("pairs of events", 659),
        ("entries under a task's hold", 41),
        ("references to records that the old store does not hold", 1),
        ("strings of an id's shape that name no old record: notification.originator", 1),
        ("new records without a partner: definitions of the Commons' mint", 201),
    ] {
        assert_eq!(counts.get(what), Some(&number), "{what}");
    }
    let tally = |records, events| Tally { records, events };
    let not_carried = [
        (Reason::SystemRoot, tally(1, 1)),
        (Reason::MintedDefinition, tally(209, 209)),
        (Reason::MintedKindOfEdge, tally(20, 20)),
        (Reason::MovedDefinition, tally(36, 36)),
        (Reason::UndoneSessionRecord, tally(1, 3)),
    ];
    let account = Account { carried: tally(462, 659), not_carried: not_carried.into(), without_partner: tally(0, 0) };
    assert_eq!(comparison.account, account);
    assert_eq!((OLD.records.len(), OLD.events.len()), (729, 928));
    let [reference] = &comparison.carried_as_it_is.absent_references[..] else {
        panic!("{:?}", comparison.carried_as_it_is.absent_references)
    };
    assert_eq!((reference.property.as_str(), reference.known_by_a_former_id), ("relation.to_id", true));
    assert!(comparison.row_order.iter().all(|order| order.out_of_place.is_empty()));
}
