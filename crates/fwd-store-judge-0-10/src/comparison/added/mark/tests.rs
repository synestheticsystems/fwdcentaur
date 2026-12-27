use crate::findings::Check;
use crate::store::Id;
use crate::test_stores::carried::{added, carried, faults, faults_after, judged, UNMIGRATED};

#[test]
fn a_store_that_does_not_define_the_mark_gets_its_three_definitions_and_no_other() {
    let new = carried(&UNMIGRATED);
    let (found, counts, _) = judged(&UNMIGRATED, &new.store());
    assert_eq!(found, []);
    assert_eq!(counts["new records without a partner: the definition of the mark"], 3);
    for part in ["component", "property", "declaration"] {
        let id = added(&format!("the mark's {part}"), Id([0; 32]));
        let mut without = carried(&UNMIGRATED);
        without.events.retain(|event| event.id != id);
        assert!(faults(&UNMIGRATED, &without.store()).contains(&Check::MarkNotDefined), "{part}");
        let mut late = carried(&UNMIGRATED);
        late.event(id).timestamp += 1;
        assert_eq!(faults(&UNMIGRATED, &late.store()), [Check::AddedAtAnotherTime].into(), "{part}");
    }
}

#[test]
fn a_second_definition_of_the_mark_is_a_fault_where_the_old_store_has_one() {
    let mark = carried(&UNMIGRATED).events.into_iter().filter(|event| {
        ["component", "property", "declaration"]
            .iter()
            .any(|part| event.id == added(&format!("the mark's {part}"), Id([0; 32])))
    });
    assert_eq!(faults_after(|new| new.events.extend(mark)), [Check::NewRecordWithoutPartner].into());
}
