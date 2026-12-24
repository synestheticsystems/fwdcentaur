use std::collections::BTreeSet;

use super::Stage;
use crate::carried::{carried, carried_alone, creation, faults_after, judged, new_component, OLD, TABLE};
use crate::comparison::compare;
use crate::findings::{Check, Findings};
use crate::store::{Id, Operation};

#[test]
fn what_the_fixture_gets_besides_has_its_known_counts() {
    let (_, counts, comparison) = judged(&OLD, &carried(&OLD).store());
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

#[test]
fn a_store_that_nothing_was_added_to_passes_as_carried_and_not_as_finished() {
    let new = carried_alone(&OLD).store();
    let found = |stage, new: &_| -> BTreeSet<Check> {
        let mut findings = Findings::default();
        compare(&OLD, new, &TABLE, stage, &mut findings);
        findings.into_parts().0.into_iter().map(|finding| finding.check).collect()
    };
    assert_eq!(found(Stage::Carried, &new), [].into());
    let missing = [Check::FormerIdMissing, Check::NotOneCommentOfAHold, Check::NumberOfEventsDiffers];
    assert_eq!(found(Stage::Finished, &new), missing.into());
    let too_much = found(Stage::Carried, &carried(&OLD).store());
    assert!(too_much.is_superset(&[Check::NewRecordWithoutPartner, Check::NewEventWithoutPartner].into()));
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
