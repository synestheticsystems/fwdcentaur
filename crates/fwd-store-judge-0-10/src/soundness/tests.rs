use std::collections::BTreeSet;

use ankurah::proto::{EventBody, SystemComponent, SystemProperty};
use ankurah::{ComponentId, EntityId, PropertyId, Value as PublishedValue};
use rusqlite::{params, Connection};

use super::check;
use crate::findings::{Check, Findings, Side};
use crate::store::{BuiltInProperty, Id, Operation, Origin, Property, Store, Value};
use crate::test_stores::carried::{entries, own_property, record, text_written, Events, OLD};
use crate::test_stores::small_store::{creation, faults, faults_after, member, set, store_of, without_its_key, Things};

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
fn a_value_of_another_kind_under_a_property_that_is_built_in_is_a_fault() {
    let declaration = *OLD.catalog.declarations.keys().next().unwrap();
    let optional = Property::BuiltIn(BuiltInProperty::Optional);
    let found = faults_in_events(|old| {
        let was = entries(old.event(declaration)).insert(optional, Some(Value::Text("no".to_owned())));
        assert!(matches!(was, Some(Some(Value::Bool(_)))), "{was:?}");
    });
    assert_eq!(found, [Check::KindNotAsDeclared].into());
}

#[test]
fn a_text_under_a_key_that_is_not_defined_or_is_a_value_s_is_a_fault() {
    for (key, check) in
        [(Id([1; 32]), Check::KeyNotInCatalog), (own_property(&OLD, "task", "status"), Check::BackendNotAsDeclared)]
    {
        let task = record("Sweep the pier");
        let edit = Operation::Edits(vec![text_written(key, "words")]);
        let mut both = Events::of(&OLD);
        both.event(task).operations.push(edit);
        let mut in_the_event = both.store();
        in_the_event.records.get_mut(&task).unwrap().state.as_mut().unwrap().texts.remove(&key).unwrap();
        let mut in_the_state = Events::of(&OLD).store();
        let state = in_the_state.records.get_mut(&task).unwrap().state.as_mut().unwrap();
        state.texts.insert(key, "words".to_owned());
        for store in [in_the_event, in_the_state] {
            assert_eq!(faults_of(&store), [check].into());
        }
    }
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
        let found = faults_of(&store_of(&things.events));
        things.events.pop();
        found
    };
    let of_a_stranger = check(30, [(stranger, Some(PublishedValue::I64(1)))].into());
    assert_eq!(of_a_stranger, [Check::KeyNotInCatalog].into());
    let of_a_text = check(31, [(count, Some(PublishedValue::String("a value".to_owned())))].into());
    assert_eq!(of_a_text, [Check::BackendNotAsDeclared].into());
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

#[test]
fn a_trigger_or_a_view_is_a_fault() {
    for sql in [
        r#"CREATE TRIGGER "refuse" BEFORE INSERT ON "thing" BEGIN SELECT RAISE(ABORT, 'no more'); END"#,
        r#"CREATE VIEW "names" AS SELECT "name" FROM "thing""#,
    ] {
        assert_eq!(faults_after(&Things::new(), sql), [Check::TriggerOrView].into(), "{sql}");
    }
}

#[test]
fn a_setting_beside_the_version_is_a_fault_and_so_is_a_second_version() {
    for setting in ["'compacted', '1'", "'protocol_version', '2'"] {
        let sql = format!(r#"{} INSERT INTO "_ankurah_meta" VALUES ({setting})"#, without_its_key("_ankurah_meta"));
        assert_eq!(faults_after(&Things::new(), &sql), [Check::SettingBesideTheVersion].into(), "{setting}");
    }
}
