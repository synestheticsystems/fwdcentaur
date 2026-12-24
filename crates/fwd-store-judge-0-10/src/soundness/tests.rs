use std::collections::BTreeSet;

use ankurah::proto::{EventBody, SystemComponent, SystemProperty};
use ankurah::{ComponentId, EntityId, PropertyId, Value as PublishedValue};
use rusqlite::{params, Connection};

use super::check;
use crate::carried::{own_property, record, Events, OLD};
use crate::findings::{Check, Findings, Side};
use crate::published_file::{creation, faults, faults_after, member, set, Things};
use crate::store::{Id, Origin, Property, Store, Value};

fn faults_of(store: &Store) -> BTreeSet<Check> {
    let mut findings = Findings::default();
    check(store, Side::Old, &mut findings);
    findings.into_parts().0.into_iter().map(|finding| finding.check).collect()
}

/// The checks that do not hold for the fixture's old store once `change` is made to its events.
fn faults_in_events(change: impl FnOnce(&mut Events)) -> BTreeSet<Check> {
    let mut old = Events::of(&OLD);
    change(&mut old);
    faults_of(&old.store())
}

/// The last event of a task that has several.
fn last_update() -> Id {
    let task = &OLD.records[&record("Draw and hang the north pier's board")];
    OLD.events_of(task).last().unwrap().id
}

#[test]
fn an_event_whose_id_is_not_its_hash_is_a_fault() {
    let update = last_update();
    assert_eq!(faults_in_events(|old| old.event(update).hash = Id([1; 32])), [Check::EventIdNotItsHash].into());
}

#[test]
fn a_creation_event_of_another_record_is_a_fault() {
    let task = record("Sweep the pier");
    let found = faults_in_events(|old| old.event(task).record = Id([1; 32]));
    assert!(found.contains(&Check::CreationNamesAnotherRecord), "{found:?}");
}

#[test]
fn a_record_without_a_creation_event_or_with_two_is_a_fault() {
    let update = last_update();
    let found = faults_in_events(|old| old.event(update).origin = Origin::Creation { root: None });
    assert!(found.is_superset(&[Check::NotOneCreationEvent, Check::CreationWithParents].into()), "{found:?}");
    let task = record("Sweep the pier");
    let found = faults_in_events(|old| old.event(task).origin = Origin::Update);
    assert_eq!(found, [Check::NotOneCreationEvent, Check::UpdateWithoutParents].into());
}

#[test]
fn a_parent_that_is_not_there_or_at_another_generation_is_a_fault() {
    let update = last_update();
    let found = faults_in_events(|old| old.event(update).parents[0].1 = Id([1; 32]));
    assert!(found.contains(&Check::ParentNotOfTheRecord), "{found:?}");
    let other = record("Sweep the pier");
    let found = faults_in_events(|old| old.event(update).parents = vec![(1, other)]);
    assert!(found.contains(&Check::ParentNotOfTheRecord), "{found:?}");
    let found = faults_in_events(|old| old.event(update).parents[0].0 += 1);
    assert_eq!(found, [Check::ParentAtAnotherGeneration].into());
}

#[test]
fn an_attested_event_and_a_named_author_are_faults() {
    let update = last_update();
    assert_eq!(faults_in_events(|old| old.event(update).attested = true), [Check::Attested].into());
    assert_eq!(faults_in_events(|old| old.event(update).names_author = true), [Check::AuthorNamed].into());
}

#[test]
fn a_value_of_another_kind_than_declared_is_a_fault() {
    let status = own_property(&OLD, "task", "status");
    let found = faults_in_events(|old| *old.values(status).next().unwrap().1 = Some(Value::I64(1)));
    assert_eq!(found, [Check::KindNotAsDeclared].into());
}

#[test]
fn a_state_that_its_events_do_not_give_is_a_fault() {
    let task = record("Draw and hang the north pier's board");
    let status = Property::Defined(own_property(&OLD, "task", "status"));
    let found = |change: &dyn Fn(&mut Store)| {
        let mut store = Events::of(&OLD).store();
        change(&mut store);
        faults_of(&store)
    };
    let state = |store: &mut Store, change: &dyn Fn(&mut crate::store::State)| {
        change(store.records.get_mut(&task).unwrap().state.as_mut().unwrap());
    };
    let value = found(&|store| {
        state(store, &|state| {
            state.values.remove(&status);
        });
    });
    assert_eq!(value, [Check::PresentValueNotOfEvents].into());
    let writer = found(&|store| state(store, &|state| state.values.get_mut(&status).unwrap().generation = 1));
    assert_eq!(writer, [Check::PresentValueNotOfEvents].into());
    let head = found(&|store| state(store, &|state| state.head = vec![(1, task)]));
    assert_eq!(head, [Check::HeadNotTheLastEvents].into());
    let attested = found(&|store| state(store, &|state| state.attested = true));
    assert_eq!(attested, [Check::Attested].into());
    let missing = found(&|store| store.records.get_mut(&task).unwrap().state = None);
    assert_eq!(missing, [Check::RecordWithoutState].into());
    let alone = found(&|store| {
        store
            .records
            .insert(Id([1; 32]), crate::store::Record { state: Some(Default::default()), ..Default::default() });
    });
    assert_eq!(alone, [Check::StateWithoutEvents].into());
}

#[test]
fn a_new_event_with_another_time_in_its_row_is_a_fault() {
    let things = Things::new();
    let folder = tempfile::tempdir().unwrap();
    let path = things.write(folder.path());
    let event = things.events.last().unwrap();
    let mut body = event.body.clone();
    if let EventBody::Update { timestamp, .. } = &mut body {
        *timestamp += 1;
    }
    let row = params![bincode::serialize(&body).unwrap(), event.id().to_base64()];
    let file = Connection::open(&path).unwrap();
    file.execute(r#"UPDATE "_ankurah_event" SET "body" = ? WHERE "id" = ?"#, row).unwrap();
    drop(file);
    assert_eq!(faults(&path), [Check::EventIdNotItsHash].into());
}

#[test]
fn a_present_text_that_the_events_do_not_give_is_a_fault() {
    let things = Things::new();
    // The state of the first thing in the place of the second's, with its text, but at the second's head.
    let sql = format!(
        r#"UPDATE "_ankurah_entity" SET "state_buffer" =
           (SELECT "state_buffer" FROM "_ankurah_entity" WHERE "id" = '{}') WHERE "id" = '{}'"#,
        things.first, things.second
    );
    let found = faults_after(&things, &sql);
    assert!(found.contains(&Check::TextNotOfEvents), "{found:?}");
    assert!(found.contains(&Check::PresentValueNotOfEvents), "{found:?}");
}

#[test]
fn an_event_that_uses_what_the_catalog_does_not_define_is_a_fault() {
    let mut things = Things::new();
    let stranger = PropertyId::EntityId(EntityId::from_bytes([1; 32]));
    let count = PropertyId::EntityId(things.properties["body"]);
    let mut check = |nonce, entries| {
        things.events.push(creation(nonce, vec![set(entries), member(ComponentId::EntityId(things.component))]));
        let found = store_faults(&things.events);
        things.events.pop();
        found
    };
    let of_a_stranger = check(30, [(stranger, Some(PublishedValue::I64(1)))].into());
    assert_eq!(of_a_stranger, [Check::KeyNotInCatalog].into());
    let of_a_text = check(31, [(count, Some(PublishedValue::String("a value".to_owned())))].into());
    assert_eq!(of_a_text, [Check::BackendNotAsDeclared].into());
}

/// The faults of the events alone, for a store that no file could be laid out for.
fn store_faults(events: &[ankurah::proto::Event]) -> BTreeSet<Check> {
    let rows = events.iter().map(|event| crate::store::EventRow {
        id: event.id().to_base64(),
        record: event.entity_id.to_base64(),
        body: bincode::serialize(&event.body).unwrap(),
        parents: serde_json::to_string(&event.parent).unwrap(),
        attestations: bincode::serialize(&Vec::<Vec<u8>>::new()).unwrap(),
    });
    let read = |row| <crate::store::Published as crate::store::Format>::event(&row).unwrap();
    let events = Events { events: rows.map(read).collect(), order: Default::default() };
    faults_of(&events.store())
}

#[test]
fn a_component_that_the_catalog_does_not_define_is_a_fault() {
    let things = Things::new();
    // The definition of the component is gone, and with it the label its table was named by.
    let sql = format!(
        r#"DELETE FROM "_ankurah_event" WHERE "id" = '{0}'; DELETE FROM "_ankurah_entity" WHERE "id" = '{0}'"#,
        things.component
    );
    let found = faults_after(&things, &sql);
    assert!(found.contains(&Check::ComponentNotInCatalog), "{found:?}");
}

#[test]
fn two_components_of_one_label_are_a_fault() {
    let mut things = Things::new();
    let label = [(SystemProperty::Label, "thing"), (SystemProperty::Name, "Another")];
    let label = label.map(|(key, text)| (PropertyId::System(key), Some(PublishedValue::String(text.to_owned()))));
    things.events.push(creation(30, vec![set(label.into()), member(ComponentId::System(SystemComponent::Model))]));
    assert_eq!(faults_after(&things, ""), [Check::LabelOfTwoComponents].into());
}

#[test]
fn a_damaged_file_is_a_fault() {
    // The rows with nothing in the column stand in a table that says it always has something.
    let sql = r#"PRAGMA writable_schema = ON;
        UPDATE "sqlite_master" SET "sql" = replace("sql", '"tags"', '"tags" NOT NULL') WHERE "name" = 'thing';"#;
    assert_eq!(faults_after(&Things::new(), sql), [Check::FileDamaged].into());
}

#[test]
fn an_entry_in_the_engine_s_ordered_maps_is_a_fault_and_an_empty_table_of_them_is_none() {
    let table = r#"CREATE TABLE "_ankurah_map" ("map" TEXT, "key" BLOB, "value" BLOB);"#;
    assert_eq!(faults_after(&Things::new(), table), [].into());
    let entry = format!(r#"{table} INSERT INTO "_ankurah_map" VALUES ('m', x'00', x'00')"#);
    assert_eq!(faults_after(&Things::new(), &entry), [Check::OrderedMapHoldsEntries].into());
}
