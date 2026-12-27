use std::collections::BTreeSet;

use crate::findings::Check;
use crate::store::{Id, Operation, Value};
use crate::test_stores::carried::{
    added, carried, faults, faults_after, own_property, partner, record, text_written, Events, OLD,
};

const TASK: &str = "Nail up the south board";

/// The checks that do not hold once the former id that was added for a task says `text`.
fn faults_with_former_id(text: &str) -> BTreeSet<Check> {
    let former_id = added("former id", record(TASK));
    let key = partner(own_property(&OLD, "formerid", "former"));
    faults_after(|new| {
        let edit = Operation::Edits(vec![text_written(key, text)]);
        *new.event(former_id).operations.iter_mut().find(|does| matches!(does, Operation::Edits(_))).unwrap() = edit;
    })
}

#[test]
fn a_former_id_of_no_old_record_is_a_fault() {
    let found = faults_with_former_id(&Id([9; 32]).to_string());
    assert_eq!(found, [Check::FormerIdMissing, Check::FormerIdOfNothing].into());
}

#[test]
fn a_former_id_that_leads_to_two_records_is_a_fault() {
    let found = faults_with_former_id(&record("Carry the spare board inland").to_string());
    assert!(found.contains(&Check::FormerIdNotItsOwn), "{found:?}");
}

#[test]
fn a_former_id_that_begins_as_the_id_of_what_it_leads_to_or_of_another_project_s_record_is_no_fault() {
    for title in [TASK, "Carry the spare board inland"] {
        let begins_as = partner(record(title)).to_string();
        let found = faults_with_former_id(&format!("{}{}", &begins_as[..8], "A".repeat(35)));
        // The old record that the former id was for has none now.
        assert_eq!(found, [Check::FormerIdMissing, Check::FormerIdOfNothing].into(), "{title}");
    }
}

#[test]
fn two_former_ids_that_begin_alike_and_lead_to_two_records_of_a_project_are_a_fault() {
    let another = record("Sweep the pier").to_string();
    let found = faults_with_former_id(&format!("{}{}", &another[..8], "A".repeat(35)));
    let expected = [Check::FormerIdMissing, Check::FormerIdOfNothing, Check::FormerIdBeginsAsAnother];
    assert_eq!(found, expected.into());
}

#[test]
fn an_old_record_whose_project_is_no_project_is_a_fault() {
    let (task, project) = (record("Sweep the pier"), own_property(&OLD, "task", "project"));
    let mut old = Events::of(&OLD);
    let named = old.values(project).find(|(event, _)| *event == task).unwrap().1;
    *named = Some(Value::Reference(record("mira")));
    let old = old.store();
    // The former id that the task gets all the same is of nothing, since none is right for it.
    assert_eq!(faults(&old, &carried(&old).store()), [Check::NotOfOneProject, Check::FormerIdOfNothing].into());
}
