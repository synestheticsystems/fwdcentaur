use std::collections::BTreeSet;

use crate::findings::Check;
use crate::store::{Component, Event, Id, Operation, Property, Value};
use crate::test_stores::carried::{
    added, carried, entries, faults, faults_after, new_property, own_property, partner, record, text_written, Events,
    OLD,
};

const TASK: &str = "Nail up the south board";

#[test]
fn a_record_that_no_former_id_leads_to_is_a_fault_and_so_is_one_that_two_do() {
    let former_id = added("former id", record(TASK));
    let found = faults_after(|new| new.events.retain(|event| event.id != former_id));
    assert_eq!(found, [Check::FormerIdMissing].into());
    let found = faults_after(|new| {
        let event = Event {
            id: Id([9; 32]),
            hash: Id([9; 32]),
            record: Id([9; 32]),
            nonce: [9; 32],
            ..new.event(former_id).clone()
        };
        new.events.push(event);
    });
    assert_eq!(found, [Check::FormerIdTwice].into());
}

#[test]
fn a_former_id_of_another_project_or_that_leads_to_another_record_is_a_fault() {
    let former_id = added("former id", record(TASK));
    let project = OLD.records[&record("Carry the spare board inland")]
        .value(Property::Defined(own_property(&OLD, "task", "project")))
        .and_then(Value::as_reference);
    for (name, other) in [("project", project.unwrap()), ("record", record("Sweep the pier"))] {
        let found = faults_after(|new| {
            let other = Some(Value::Reference(partner(other)));
            entries(new.event(former_id)).insert(new_property("formerid", name), other).unwrap();
        });
        assert_eq!(found, [Check::AddedValueDiffers].into(), "{name}");
    }
}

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
fn a_former_id_that_is_a_record_s_id_or_leads_to_two_is_a_fault() {
    let of_a_record = faults_with_former_id(&partner(record("Carry the spare board inland")).to_string());
    assert!(of_a_record.contains(&Check::FormerIdNotItsOwn), "{of_a_record:?}");
    let of_two = faults_with_former_id(&record("Carry the spare board inland").to_string());
    assert!(of_two.contains(&Check::FormerIdNotItsOwn), "{of_two:?}");
}

#[test]
fn a_former_id_that_begins_as_the_id_of_another_record_of_its_project_is_a_fault() {
    let begins_as = |id: Id| faults_with_former_id(&format!("{}{}", &id.to_string()[..8], "A".repeat(35)));
    let found = begins_as(partner(record("Sweep the pier")));
    assert!(found.contains(&Check::FormerIdBeginsAsAnother), "{found:?}");
    let of_the_other_project = begins_as(partner(record("Carry the spare board inland")));
    assert!(!of_the_other_project.contains(&Check::FormerIdBeginsAsAnother), "{of_the_other_project:?}");
    let of_the_record_itself = begins_as(partner(record(TASK)));
    assert!(!of_the_record_itself.contains(&Check::FormerIdBeginsAsAnother), "{of_the_record_itself:?}");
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

#[test]
fn an_old_record_that_names_no_project_or_two_is_a_fault() {
    let task = record("Sweep the pier");
    let project = own_property(&OLD, "task", "project");
    let mut old = Events::of(&OLD);
    *old.values(project).find(|(event, _)| *event == task).unwrap().1 = None;
    let found = |old: &Events, new: &Events| faults(&old.store(), &new.store());
    let mut new = carried(&OLD);
    *new.values(partner(project)).find(|(event, _)| *event == partner(task)).unwrap().1 = None;
    assert!(found(&old, &new).contains(&Check::NotOfOneProject));

    // The repository of the earlier model is placed in a project by two components.
    let repository = OLD.catalog.labelled("repo").next().unwrap();
    let id = *OLD.records.iter().find(|(_, it)| it.components.contains(&Component::Defined(repository))).unwrap().0;
    let other = OLD.records[&record("Carry the spare board inland")].value(Property::Defined(project)).cloned();
    let mut old = Events::of(&OLD);
    let key = own_property(&OLD, "repo", "project");
    *old.values(key).find(|(event, _)| OLD.event(*event).unwrap().record == id).unwrap().1 = other;
    assert!(found(&old, &carried(&OLD)).contains(&Check::NotOfOneProject));
}
