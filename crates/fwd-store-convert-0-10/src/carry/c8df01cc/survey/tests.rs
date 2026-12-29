use std::collections::BTreeMap;

use rusqlite::{params, Connection};

use super::*;
use crate::carry::c8df01cc::made::{bytes, encode_lww_state, Made};
use crate::carry::c8df01cc::shapes::*;
use crate::testing::fixture;

/// The property that the component labelled `label` declares as `name`.
fn property(survey: &Survey, label: &str, name: &str) -> PropertyId {
    let named = ComponentName::NodeMade(label.into());
    let mut named = survey.catalog.properties_named(&named, name);
    let (Some(property), None) = (named.next(), named.next()) else { panic!("not one property {label}.{name}") };
    property
}

#[test]
fn each_fixture_is_read_with_the_counts_its_readme_gives() {
    for folder in ["migrated", "unmigrated", "unmarked"] {
        let (survey, readme) = (fixture::survey(folder), fixture::readme_of(folder));
        let says =
            |sentence: String| assert!(readme.contains(&sentence), "{folder}: the README does not say: {sentence}");
        says(format!("{} records and {} events.", survey.records.len(), survey.event_count()));

        // The README's table of components, of the records a node made and of those made outside one.
        let mut members: BTreeMap<ModelId, [usize; 2]> = BTreeMap::new();
        for record in &survey.records {
            let outside = matches!(record.genesis().body, EventBody::Genesis { system: None, .. });
            record
                .memberships
                .iter()
                .for_each(|component| members.entry(*component).or_default()[outside as usize] += 1);
        }
        let row = |(component, [by_node, outside]): (&ModelId, &[usize; 2])| {
            let (label, made) = match (component, survey.catalog.component_name(component)) {
                (ModelId::EntityId(id), ComponentName::Minted(_)) => {
                    (survey.catalog.models[id].label.as_str(), "minted")
                }
                (ModelId::EntityId(id), _) => (survey.catalog.models[id].label.as_str(), "node"),
                (ModelId::System(SystemModel::System), _) => ("system", ""),
                (ModelId::System(SystemModel::Model), _) => ("component", ""),
                (ModelId::System(SystemModel::Property), _) => ("property", ""),
                (ModelId::System(SystemModel::ModelProperty), _) => ("declaration", ""),
            };
            format!("| `{label}` | {made} | {by_node} | {outside} |")
        };
        let mut rows: Vec<String> = members.iter().map(row).collect();
        let table = readme.split("| Component |").nth(1).unwrap().split("\n\n").next().unwrap();
        let mut given: Vec<&str> = table.lines().filter(|line| line.starts_with("| `")).collect();
        rows.sort();
        given.sort();
        assert_eq!(rows, given, "{folder}");

        let hold = property(&survey, "task", "hold");
        let held = survey.records.iter().filter(|record| record.value(&hold).is_some()).count();
        says(format!("Tasks that hold a hold: {held}."));
        let entries = survey.records.iter().flat_map(|record| &record.writes).filter(|write| write.property == hold);
        says(format!("cleared ones included: {}.", entries.count()));

        let events = || survey.records.iter().flat_map(|record| &record.events);
        let latest = events().max_by_key(|event| event.body.timestamp()).unwrap();
        let time = latest.body.timestamp();
        says(format!("The greatest timestamp of the store is {time}, on `{}`", latest.entity_id));
        for record in survey.records.iter().filter(|record| record.state.head.0.len() > 1) {
            says(format!("The head of `{}` has {} tips.", record.id, record.state.head.0.len()));
        }
        for event in events().filter(|event| event.parent.0.len() > 1) {
            says(format!("An event of `{}` has {} parents.", event.entity_id, event.parent.0.len()));
        }
    }
}

#[test]
fn a_records_events_come_parents_first_whatever_their_order_in_the_file() {
    let whole = fixture::survey("migrated");
    let record = with_events(&whole, 3);
    let (first, last) = (record.events[0].row, record.events[2].row);
    let turned = fixture::altered(|db| {
        for (from, to) in [(first, -1), (last, first), (-1, last)] {
            db.execute(r#"UPDATE "_ankurah_event" SET "rowid" = ? WHERE "rowid" = ?"#, [to, from]).unwrap();
        }
    });
    let ids = |record: &Record| record.events.iter().map(|event| event.id).collect::<Vec<_>>();
    assert_eq!(ids(turned.unwrap().record(&record.id).unwrap()), ids(record));
}

// ---- A store that does not agree with itself ----

/// The first record with at least `events` events, one after the other, that is no definition.
pub(super) fn with_events(survey: &Survey, events: usize) -> &Record {
    survey.records.iter().find(|record| record.in_line && record.events.len() >= events).unwrap()
}

fn a_definition(survey: &Survey) -> &Record {
    survey.records.iter().find(|record| record.system_model() == Some(SystemModel::Model)).unwrap()
}

fn faults_of(read: Result<Survey, SurveyError>) -> Vec<Fault> {
    match read {
        Err(SurveyError::Unsound(faults)) => faults.0,
        other => panic!("not refused for what the store holds: {:?}", other.map(|survey| survey.records.len())),
    }
}

/// The faults of the fixture's store once `alter` has changed rows of it.
pub(super) fn faults_after(alter: impl FnOnce(&Connection)) -> Vec<Fault> {
    faults_of(fixture::altered(alter))
}

macro_rules! assert_found {
    ($faults:expr, $($fault:tt)+) => {{
        let faults = $faults;
        assert!(faults.iter().any(|fault| matches!(fault, $($fault)+)), "not among {faults:?}");
    }};
}

fn change_row(db: &Connection, table: &str, id: Id32, column: &str, value: impl rusqlite::ToSql) {
    let update = format!(r#"UPDATE "{table}" SET "{column}" = ? WHERE "id" = ?"#);
    assert_eq!(db.execute(&update, params![value, id.to_base64()]).unwrap(), 1);
}

fn change_event(db: &Connection, event: Id32, column: &str, value: impl rusqlite::ToSql) {
    change_row(db, "_ankurah_event", event, column, value);
}

/// Gives `record` the last-writer-wins state that `change` makes of its own.
pub(super) fn change_state(db: &Connection, record: &Record, change: impl FnOnce(&mut LwwState)) {
    let mut present: LwwState = record.present.clone().into_iter().collect();
    change(&mut present);
    change_lww_buffer(db, record, encode_lww_state(&present));
}

fn change_lww_buffer(db: &Connection, record: &Record, changed: Vec<u8>) {
    let mut buffers = record.state.buffers.clone();
    buffers.iter_mut().find(|(backend, _)| backend == "lww").unwrap().1 = changed;
    change_row(db, "_ankurah_entity", record.id, "state_buffer", bytes(&buffers));
}

#[test]
fn an_event_stored_twice_is_a_fault() {
    let mut made = Made::with_a_root();
    let (component, _) = made.component("kind", "word");
    let record = made.record(&[component], &[]);
    assert!(made.survey().is_ok());
    made.write_again(record);
    assert_found!(faults_of(made.survey()), Fault::EventStoredTwice { event } if *event == record);
}

#[test]
fn an_event_whose_id_is_not_its_hash_is_a_fault() {
    let survey = fixture::survey("migrated");
    let last = with_events(&survey, 2).events.last().unwrap();
    let EventBody::Update { nonce, timestamp, author, operations } = last.body.clone() else { unreachable!() };
    let body = EventBody::Update { nonce, timestamp: timestamp + 1, author, operations };
    let faults = faults_after(|db| change_event(db, last.id, "body", bytes(&body)));
    assert!(matches!(faults.as_slice(), [Fault::EventIdNotItsHash { event, .. }] if *event == last.id), "{faults:?}");
}

#[test]
fn a_creation_event_stored_for_another_record_is_a_fault() {
    let survey = fixture::survey("migrated");
    let (creation, other) = (with_events(&survey, 2).id, a_definition(&survey).id);
    let faults = faults_after(|db| change_event(db, creation, "entity_id", other.to_base64()));
    assert_found!(faults, Fault::CreationIdNotItsRecords { event, record } if (*event, *record) == (creation, other));
}

#[test]
fn a_creation_event_with_a_parent_is_a_fault() {
    let survey = fixture::survey("migrated");
    let creation = with_events(&survey, 2).id;
    let parent = Clock(vec![(1, a_definition(&survey).id)]).to_json();
    let faults = faults_after(|db| change_event(db, creation, "parent", parent));
    assert_found!(faults, Fault::CreationWithParent { event } if *event == creation);
}

#[test]
fn an_update_event_without_a_parent_is_a_fault() {
    let survey = fixture::survey("migrated");
    let update = with_events(&survey, 2).events[1].id;
    let faults = faults_after(|db| change_event(db, update, "parent", "[]"));
    assert_found!(faults, Fault::UpdateWithoutParent { event } if *event == update);
}

#[test]
fn a_record_without_an_event_is_a_fault() {
    let survey = fixture::survey("migrated");
    let id = with_events(&survey, 2).id;
    let faults = faults_after(|db| {
        db.execute(r#"DELETE FROM "_ankurah_event" WHERE "entity_id" = ?"#, [id.to_base64()]).unwrap();
    });
    assert_found!(faults, Fault::RecordWithoutEvents { record } if *record == id);
}

#[test]
fn a_record_without_its_creation_event_is_a_fault() {
    let survey = fixture::survey("migrated");
    let id = with_events(&survey, 2).id;
    let faults = faults_after(|db| {
        db.execute(r#"DELETE FROM "_ankurah_event" WHERE "id" = ?"#, [id.to_base64()]).unwrap();
    });
    assert_found!(faults, Fault::NotOneCreation { record, creations: 0 } if *record == id);
}

#[test]
fn events_of_a_record_without_a_state_are_a_fault() {
    let survey = fixture::survey("migrated");
    let gone = with_events(&survey, 2);
    let faults = faults_after(|db| {
        db.execute(r#"DELETE FROM "_ankurah_entity" WHERE "id" = ?"#, [gone.id.to_base64()]).unwrap();
    });
    let count = gone.events.len();
    assert_found!(faults, Fault::EventsWithoutRecord { record, events } if (*record, *events) == (gone.id, count));
}

#[test]
fn a_parent_that_is_no_event_of_the_record_is_a_fault() {
    let survey = fixture::survey("migrated");
    let (child, elsewhere) = (with_events(&survey, 2).events[1].id, a_definition(&survey).id);
    let faults = faults_after(|db| change_event(db, child, "parent", Clock(vec![(1, elsewhere)]).to_json()));
    assert_found!(faults, Fault::ParentNotOfTheRecord { event, parent } if (*event, *parent) == (child, elsewhere));
}

#[test]
fn a_parent_named_at_another_generation_than_its_own_is_a_fault() {
    let survey = fixture::survey("migrated");
    let record = with_events(&survey, 2);
    let child = record.events[1].id;
    let faults = faults_after(|db| change_event(db, child, "parent", Clock(vec![(5, record.id)]).to_json()));
    assert_found!(faults, Fault::ParentGenerationDiffers { event, claimed: 5, known: 1, .. } if *event == child);
}

#[test]
fn a_head_that_is_not_the_last_event_is_a_fault() {
    let survey = fixture::survey("migrated");
    let record = with_events(&survey, 2);
    let head = Clock(vec![(1, record.id)]).to_json();
    let faults = faults_after(|db| change_row(db, "_ankurah_entity", record.id, "head", head));
    assert!(
        matches!(faults.as_slice(), [Fault::HeadIsNotTheTips { record: id, .. }] if *id == record.id),
        "{faults:?}"
    );
}

#[test]
fn a_component_added_twice_to_one_record_is_a_fault() {
    let mut made = Made::with_a_root();
    let (kind, _) = made.component("kind", "word");
    let id = made.record(&[kind], &[]);
    made.update(id, &[kind], &[]);
    let faults = faults_of(made.survey());
    assert!(
        matches!(faults.as_slice(), [Fault::ComponentAddedTwice { record, component }] if (*record, *component) == (id, kind)),
        "{faults:?}"
    );
}

#[test]
fn a_stored_membership_that_is_not_what_the_events_add_is_a_fault() {
    let survey = fixture::survey("migrated");
    let id = with_events(&survey, 2).id;
    let faults = faults_after(|db| {
        db.execute(r#"DELETE FROM "_ankurah_entity_model" WHERE "entity_id" = ?"#, [id.to_base64()]).unwrap();
    });
    assert!(matches!(faults.as_slice(), [Fault::StoredMembershipsDiffer { record }] if *record == id), "{faults:?}");
}

#[test]
fn a_stored_membership_of_no_record_is_a_fault() {
    let absent = Id32([7; 32]);
    let faults = faults_after(|db| {
        let row = params![absent.to_base64(), bytes(&ModelId::System(SystemModel::Model))];
        db.execute(r#"INSERT INTO "_ankurah_entity_model" VALUES (?, ?)"#, row).unwrap();
    });
    assert!(matches!(faults.as_slice(), [Fault::MembershipOfNoRecord { record }] if *record == absent), "{faults:?}");
}

/// Asserts that a store is refused for the table of a component alone, once `alter` has changed it. It is given the
/// table's name and a record that is in the component.
fn assert_not_the_members(alter: impl FnOnce(&Connection, &str, Id32)) {
    let survey = fixture::survey("migrated");
    let member = with_events(&survey, 2);
    let component = member.memberships[0];
    let mut names = fixture::store("migrated").table_names().unwrap().into_iter();
    let (_, table) = names.find(|(of, _)| *of == component).unwrap();
    let faults = faults_after(|db| alter(db, &table, member.id));
    assert!(
        matches!(faults.as_slice(), [Fault::RowsAreNotTheMembers { component: of }] if *of == component),
        "{faults:?}"
    );
}

#[test]
fn a_component_whose_table_lacks_the_row_of_a_member_is_a_fault() {
    assert_not_the_members(|db, table, member| {
        assert_eq!(db.execute(&format!(r#"DELETE FROM "{table}" WHERE "id" = ?"#), [member.to_base64()]).unwrap(), 1);
    });
}

#[test]
fn a_component_with_members_and_no_table_is_a_fault() {
    assert_not_the_members(|db, table, _| {
        db.execute(&format!(r#"DROP TABLE "{table}""#), []).unwrap();
        let of_table = r#"DELETE FROM "_ankurah_sqlite_model_map" WHERE "materialization_table_name" = ?"#;
        assert_eq!(db.execute(of_table, [table]).unwrap(), 1);
    });
}

#[test]
fn a_row_of_a_record_that_is_not_in_the_component_and_one_of_no_record_are_faults() {
    let of_another_component = a_definition(&fixture::survey("migrated")).id;
    for stray in [of_another_component, Id32([7; 32])] {
        assert_not_the_members(|db, table, _| {
            db.execute(&format!(r#"INSERT INTO "{table}" ("id") VALUES (?)"#), [stray.to_base64()]).unwrap();
        });
    }
}

/// The engine's table has the id for its key. This makes the table anew with none, so that two rows can have one id.
fn take_the_key_away(db: &Connection, table: &str) {
    db.execute_batch(&format!(
        r#"CREATE TABLE "copy" AS SELECT * FROM "{table}"; DROP TABLE "{table}"; ALTER TABLE "copy" RENAME TO "{table}";"#
    ))
    .unwrap();
}

/// There are as many rows as members still, here and in the next test.
#[test]
fn a_member_whose_row_has_the_id_of_no_record_is_a_fault() {
    assert_not_the_members(|db, table, member| {
        let stray = format!(r#"UPDATE "{table}" SET "id" = ? WHERE "id" = ?"#);
        assert_eq!(db.execute(&stray, [Id32([7; 32]).to_base64(), member.to_base64()]).unwrap(), 1);
    });
}

#[test]
fn a_member_whose_row_has_the_id_of_another_member_is_a_fault() {
    assert_not_the_members(|db, table, member| {
        take_the_key_away(db, table);
        let of_another = format!(
            r#"UPDATE "{table}" SET "id" = (SELECT min("id") FROM "{table}" WHERE "id" <> ?1) WHERE "id" = ?1"#
        );
        assert_eq!(db.execute(&of_another, [member.to_base64()]).unwrap(), 1);
    });
}

#[test]
fn a_member_with_two_rows_in_the_table_is_a_fault() {
    assert_not_the_members(|db, table, member| {
        take_the_key_away(db, table);
        db.execute(&format!(r#"INSERT INTO "{table}" ("id") VALUES (?)"#), [member.to_base64()]).unwrap();
    });
}

#[test]
fn a_definition_whose_state_does_not_decode_is_a_fault() {
    let survey = fixture::survey("migrated");
    let definition = a_definition(&survey);
    let faults = faults_after(|db| change_lww_buffer(db, definition, vec![1]));
    assert_found!(faults, Fault::CatalogStateDoesNotDecode { record, error: ShapeError::StateVersion(1) } if *record == definition.id);
}

#[test]
fn a_definition_that_lacks_a_value_is_a_fault() {
    let survey = fixture::survey("migrated");
    let one_of = |kind| survey.records.iter().find(|record| record.system_model() == Some(kind)).unwrap();
    for (kind, value) in [
        (SystemModel::Model, SystemProperty::Label),
        (SystemModel::Model, SystemProperty::Name),
        (SystemModel::Property, SystemProperty::Name),
        (SystemModel::ModelProperty, SystemProperty::Optional),
    ] {
        let definition = one_of(kind);
        let without = PropertyId::System(value);
        let faults = faults_after(|db| {
            change_state(db, definition, |present| present.retain(|(property, _)| *property != without));
        });
        assert_found!(faults, Fault::CatalogValueMissing { record, lacking }
            if (*record, *lacking) == (definition.id, value.as_str()));
    }
}

#[test]
fn a_state_that_does_not_decode_is_a_fault() {
    let survey = fixture::survey("migrated");
    let record = with_events(&survey, 2);
    let faults = faults_after(|db| change_lww_buffer(db, record, Vec::new()));
    assert_found!(faults, Fault::StateDoesNotDecode { record: id, error: ShapeError::EmptyState } if *id == record.id);
}

#[test]
fn a_change_that_does_not_decode_is_a_fault() {
    let survey = fixture::survey("migrated");
    let last = with_events(&survey, 2).events.last().unwrap();
    let EventBody::Update { nonce, timestamp, author, .. } = last.body.clone() else { unreachable!() };
    let diff = bytes(&LwwDiff { version: 9, data: Vec::new() });
    let operations = vec![Operation::Backend { backend: "lww".into(), operations: vec![BackendOperation { diff }] }];
    let body = EventBody::Update { nonce, timestamp, author, operations };
    let faults = faults_after(|db| change_event(db, last.id, "body", bytes(&body)));
    assert_found!(faults, Fault::ChangeDoesNotDecode { event, error: ShapeError::ChangeVersion(9) } if *event == last.id);
}
