use crate::findings::Check;
use crate::store::{Id, Operation};
use crate::test_stores::carried::{carried, carried_alone, creation, faults, faults_after, judged, new_component, OLD};
use crate::test_stores::pair_of_folders::NEW;

#[test]
fn what_the_fixture_gets_besides_has_its_known_counts() {
    for new in [&carried(&OLD).store(), &*NEW] {
        let (_, counts, comparison) = judged(&OLD, new);
        for (what, number) in [
            ("former ids: carried", 8),
            ("former ids: added", 171),
            ("new records without a partner: comments of holds", 14),
            ("new events without a partner in carried records: a task put on hold", 9),
        ] {
            assert_eq!(counts.get(what), Some(&number), "{what}");
        }
        assert_eq!(comparison.time_of_additions, Some(1798146263270));
    }
}

#[test]
fn a_store_that_nothing_was_added_to_lacks_the_former_ids_and_what_became_of_the_holds() {
    let found = faults(&OLD, &carried_alone(&OLD).store());
    let missing = [Check::FormerIdMissing, Check::NotOneCommentOfAHold, Check::NumberOfEventsDiffers];
    assert_eq!(found, missing.into());
}

#[test]
fn a_notification_that_nobody_was_sent_is_a_fault() {
    let found = faults_after(|new| {
        let mut event = creation(Id([9; 32]));
        event.operations.push(Operation::Membership(new_component("notification")));
        new.events.push(event);
    });
    assert_eq!(found, [Check::NewRecordWithoutPartner].into());
}
