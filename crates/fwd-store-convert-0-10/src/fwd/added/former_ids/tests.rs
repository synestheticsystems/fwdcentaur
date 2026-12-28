use std::collections::{BTreeMap, BTreeSet};

use ankurah::core::storage::StorageEngine;
use ankurah::policy::DEFAULT_CONTEXT;
use ankurah::EntityId;
use ankurah_storage_sqlite::SqliteStorageEngine;
use fwd_core::durable;
use fwd_core::model::FormerId;
use fwd_core::project_graph::NodeGraph;

use crate::carry::c8df01cc::shapes::{PropertyId, Value as Old};
use crate::carry::translation::Present;
use crate::fwd::added::tests::form;
use crate::fwd::former::own::Own;
use crate::fwd::plan::not_carried::WhyLeft;
use crate::testing::converted::{on_a_copy, Converted, FIXTURE, UNMARKED};

/// What the former ids that were made say: the old id, with the project and the record.
fn said(converted: &Converted) -> BTreeMap<String, (EntityId, EntityId)> {
    let property = |name| converted.own_property("formerid", name);
    let mut said = BTreeMap::new();
    for event in &converted.conversion.added.in_any_order {
        let present = Present::of([event]);
        let reference = |name| match present.value(&property(name)) {
            Some(ankurah::Value::Ref(id)) => *id,
            other => panic!("{other:?}"),
        };
        let former = present.text(&property("former")).unwrap();
        assert_eq!(said.insert(former, (reference("project"), reference("record"))), None, "one old id twice");
    }
    said
}

/// The project that a record's own component or its placement names, for every record that has one, by reading
/// the former store alone.
fn projects(converted: &Converted) -> BTreeMap<String, (EntityId, EntityId)> {
    let old = &converted.old;
    let own = Own::of(&old.catalog).unwrap();
    let labels = old.catalog.models.values().filter(|model| model.node_made && model.label != "formerid");
    // The component of a repository's older shape names its project too, and is on a record that is placed.
    let projects: Vec<PropertyId> =
        labels.filter_map(|model| own.property(&model.label, "project")).map(PropertyId::EntityId).collect();
    let mut found = BTreeMap::new();
    for record in &old.records {
        let named = projects.iter().filter_map(|property| record.value(property)).next();
        let (Some(Old::EntityId(project)), Some(new)) =
            (named, converted.conversion.translation.record_ids.get(&record.id))
        else {
            continue;
        };
        found.insert(record.id.to_base64(), (converted.new_id(project), *new));
    }
    found
}

#[test]
fn each_carried_record_of_a_project_but_a_former_id_gets_one_with_its_project_and_no_other_record_does() {
    for (converted, expected) in [(&*FIXTURE, 171), (&*UNMARKED, 29)] {
        let said = said(converted);
        assert_eq!(said, projects(converted));
        assert_eq!(said.len(), expected);
        assert_eq!(converted.conversion.expected.inventory.former_ids, expected);
    }
}

#[test]
fn a_record_of_an_undone_conversation_gets_none() {
    let conversion = &FIXTURE.conversion;
    let undone = conversion.not_carried.records().filter(|(_, reason)| *reason == WhyLeft::UndoneSessionRecord);
    let undone: Vec<String> = undone.map(|(record, _)| record.to_base64()).collect();
    assert_eq!(undone.len(), 1);
    assert!(!said(&FIXTURE).contains_key(&undone[0]));
}

#[test]
fn one_that_is_made_has_the_form_of_one_that_fwd_made() {
    let component = FIXTURE.own("formerid");
    let carried = FIXTURE.conversion.translation.records.iter();
    let carried = carried.filter(|record| record.present().components.contains(&component));
    let carried: Vec<_> = carried.map(|record| form(&record.events[0].new)).collect();
    assert_eq!(carried.len(), 8);
    let made: Vec<_> = FIXTURE.conversion.added.in_any_order.iter().map(form).collect();
    assert!(carried.iter().chain(&made).all(|form| *form == carried[0]), "{:?} and {:?}", carried[0], made[0]);
}

/// fwd reads a former id through its struct, so one written through that struct is what a run's has to look like.
#[test]
fn one_that_is_made_has_the_form_of_one_written_through_fwds_struct() {
    let made = &FIXTURE.conversion.added.in_any_order[0];
    let of_fwd = on_a_copy(&FIXTURE.store(), |copy| async move {
        let node = durable::open(SqliteStorageEngine::open(&copy).await.unwrap()).await.unwrap();
        let projects = NodeGraph::new(node.context_async(DEFAULT_CONTEXT).await.unwrap()).projects().await.unwrap();
        let transaction = projects[0].begin();
        let former = made.entity_id.to_base64();
        let former_id = FormerId { project: projects[0].project(), former, record: projects[0].record() };
        let record = transaction.create(&former_id).await.unwrap().id();
        transaction.commit().await.unwrap();
        SqliteStorageEngine::open(&copy).await.unwrap().dump_entity_events(record).await.unwrap()
    });
    let [of_fwd] = &of_fwd[..] else { panic!("{} events", of_fwd.len()) };
    assert_eq!(form(made), form(&of_fwd.payload));
}

#[test]
fn they_stand_in_the_order_of_the_old_ids_as_text() {
    let property = FIXTURE.own_property("formerid", "former");
    let made = FIXTURE.conversion.added.in_any_order.iter();
    let texts: Vec<String> = made.map(|event| Present::of([event]).text(&property).unwrap()).collect();
    assert!(texts.windows(2).all(|two| two[0] < two[1]));
    let records: BTreeSet<&String> = texts.iter().collect();
    assert_eq!(records.len(), texts.len());
}
