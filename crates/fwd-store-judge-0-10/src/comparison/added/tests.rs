use yrs::{ReadTxn, StateVector, Text, Transact};

use crate::findings::Check;
use crate::store::{Id, Operation, TextChange};
use crate::test_stores::carried::{
    added, carried, carried_alone, creation, faults, faults_after, general, judged, new_component, own_property,
    partner, record, OLD,
};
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
fn an_added_record_with_a_second_text_is_a_fault() {
    let task = record("Sweep the pier");
    let former = partner(own_property(&OLD, "formerid", "former"));
    let document = yrs::Doc::with_client_id(1);
    for (key, text) in [(former, task.to_string()), (general("reason").1, "words".to_owned())] {
        let place = document.get_or_insert_text(key.to_string().as_str());
        place.push(&mut document.transact_mut(), &text);
    }
    let both = TextChange::read(document.transact().encode_diff_v2(&StateVector::default())).unwrap();
    let found = faults_after(|new| {
        let operations = &mut new.event(added("former id", task)).operations;
        *operations.iter_mut().find(|does| matches!(does, Operation::Edits(_))).unwrap() = Operation::Edits(vec![both]);
    });
    assert_eq!(found, [Check::AddedValueDiffers].into());
}

#[test]
fn an_added_record_that_is_put_into_a_component_twice_is_a_fault() {
    let found = faults_after(|new| {
        let comment = new.event(added("comment", record("Nail up the south board")));
        comment.operations.push(Operation::Membership(new_component("message")));
    });
    assert_eq!(found, [Check::AddedRecordNotOfItsShape].into());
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
