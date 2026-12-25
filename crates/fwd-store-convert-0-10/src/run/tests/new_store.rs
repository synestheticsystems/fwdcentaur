//! The file of the new store: in which order its rows stand, that every run makes the same, and what a run
//! that fails leaves.

use std::collections::HashSet;

use ankurah::core::property::backend::{LWWBackend, PropertyBackend};
use ankurah::{proto, ComponentId, EntityId};
use ankurah_commons::messaging::Message;
use ankurah_commons::records::Created;
use rusqlite::Connection;

use super::*;
use crate::carry::c8df01cc::store::open_immutable;
use crate::carry::new_store::row_order::RowOrder;
use crate::carry::new_store::{Difference, Differences};
use crate::carry::translation::Present;
use crate::converted::{column, Converted, FIXTURE};
use crate::fwd::commons::{component, Minted};

/// The ids of the records in the table of each component, in the order of its rows.
fn rows(store: &Path) -> BTreeMap<ComponentId, Vec<EntityId>> {
    let store = open_immutable(store).unwrap();
    let tables = r#"SELECT "model_key", "materialization_table_name" FROM "_ankurah_sqlite_model_map""#;
    let rows = |(key, table): (Vec<u8>, String)| {
        let ids = column(&store, &format!(r#"SELECT "id" FROM "{table}" ORDER BY "rowid""#));
        (bincode::deserialize(&key).unwrap(), ids.iter().map(|id| EntityId::from_base64(id).unwrap()).collect())
    };
    let mut tables = store.prepare(tables).unwrap();
    let tables = tables.query_map([], |row| Ok((row.get(0)?, row.get(1)?))).unwrap();
    tables.map(|table| rows(table.unwrap())).collect()
}

/// The labels of the components whose former table has its carried records in another order than the table in
/// `store` that is in its place.
fn out_of_order(converted: &Converted, store: &Path) -> Vec<String> {
    let new = rows(store);
    let mut out_of_order = Vec::new();
    for table in &converted.old.tables {
        let ids = &converted.conversion.translation.record_ids;
        let former: Vec<EntityId> = table.rows.iter().filter_map(|record| ids.get(record).copied()).collect();
        if former.is_empty() {
            continue;
        }
        let among: HashSet<&EntityId> = former.iter().collect();
        let in_place = &new[&converted.component(&table.component)];
        let in_place: Vec<EntityId> = in_place.iter().filter(|record| among.contains(record)).copied().collect();
        if in_place != former {
            out_of_order.push(converted.old.catalog.model_label(&table.component));
        }
    }
    out_of_order
}

#[test]
fn the_rows_of_every_former_table_stand_in_their_order_and_do_not_where_no_record_is_written_again() {
    assert_eq!(out_of_order(&FIXTURE, &FIXTURE.store()), Vec::<String>::new());
    let scratch = TempDir::new().unwrap();
    let once = scratch.path().join("once.sqlite");
    FIXTURE.write(&once, &RowOrder::default());
    assert!(!out_of_order(&FIXTURE, &once).is_empty());
}

#[test]
fn what_is_added_stands_after_every_carried_row_of_its_tables_and_comments_in_the_order_of_their_holds() {
    let new = rows(&FIXTURE.store());
    let added = &FIXTURE.conversion.added;
    let ids = |events: &[proto::Event]| events.iter().map(|event| event.entity_id).collect::<Vec<_>>();
    let (comments, former_ids) = (ids(&added.in_order), ids(&added.in_any_order));
    let commons = [component::<Message>(), component::<Created>()].map(ComponentId::EntityId);
    for of_a_message in ["message", "placement", "migrated"].map(|label| FIXTURE.own(label)).into_iter().chain(commons)
    {
        let rows = &new[&of_a_message];
        assert!(rows.len() > comments.len());
        assert!(rows.ends_with(&comments), "{of_a_message}");
    }
    let rows = &new[&FIXTURE.own("formerid")];
    let last: HashSet<&EntityId> = rows[rows.len() - former_ids.len()..].iter().collect();
    assert_eq!((rows.len() - former_ids.len(), last), (8, former_ids.iter().collect()));
}

#[test]
fn a_store_whose_tables_contradict_each_other_is_converted_with_the_one_record_out_of_the_order_of_one() {
    let mut first = String::new();
    let old = fixture::altered(|db| [first, _] = fixture::first_two_rows_swapped(db, "quotation")).unwrap();
    let converted = Converted::of(old);
    let [contradicted] = &converted.conversion.row_order.contradicted[..] else { panic!("not one") };
    assert_eq!(contradicted.record.to_base64(), first);
    let out_of_order = out_of_order(&converted, &converted.store());
    assert!(matches!(&out_of_order[..], [table] if table.starts_with("text.quotation (")), "{out_of_order:?}");
}

/// Every event of a store as its table has them, in the order of the rows.
fn event_rows(store: &Path) -> Vec<[rusqlite::types::Value; 5]> {
    let store = open_immutable(store).unwrap();
    let mut events = store.prepare(r#"SELECT * FROM "_ankurah_event" ORDER BY "rowid""#).unwrap();
    assert_eq!(events.column_count(), 5);
    let events = events.query_map([], |row| Ok([0, 1, 2, 3, 4].map(|column| row.get_unwrap(column)))).unwrap();
    events.map(Result::unwrap).collect()
}

#[test]
fn a_run_leaves_one_file_with_its_report_and_a_second_run_makes_the_same_store() {
    let (scratch, data, report) = copy_and_report("migrated");
    let to = scratch.path().join("store-0.10.sqlite");
    let from = data.join("store.sqlite");
    fs::set_permissions(&from, Permissions::from_mode(0o600)).unwrap();
    let before = everything_in(&data);
    let text = convert_store(&from, &to, &report, Stop::NEVER).unwrap_or_else(|error| panic!("{error}"));
    assert!(everything_in(&data) == before, "the run changed the former folder");
    let there: BTreeSet<_> = fs::read_dir(scratch.path()).unwrap().map(|entry| entry.unwrap().path()).collect();
    assert_eq!(there, [data, report.clone(), to.clone()].into());
    assert_eq!(fs::metadata(&to).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(files_of(&report)[TEXT], text);

    let events = event_rows(&to);
    assert_eq!(events.len(), FIXTURE.conversion.expected.inventory.events());
    assert!(events == event_rows(&FIXTURE.store()), "another run wrote other events");
    assert!(rows(&to) == rows(&FIXTURE.store()), "another run wrote other records, or in another order");
}

/// The engine works out each state anew, with its own rule of which write stands.
#[test]
fn every_record_holds_the_values_that_were_worked_out_for_it_before_it_was_written() {
    let store = open_immutable(&FIXTURE.store()).unwrap();
    let mut state = store.prepare(r#"SELECT "state_buffer" FROM "_ankurah_entity" WHERE "id" = ?"#).unwrap();
    let Conversion { translation, added, .. } = &FIXTURE.conversion;
    let carried = translation.records.iter().map(|record| (record.new, Present::of(added.events_of(record))));
    let made = added.records().map(|creation| (creation.entity_id, Present::of([creation])));
    for (record, present) in carried.chain(made) {
        let buffers: Vec<u8> = state.query_row([record.to_base64()], |row| row.get(0)).unwrap();
        let buffers = proto::StateBuffers(bincode::deserialize(&buffers).unwrap());
        let values = LWWBackend::from_state_buffer(&buffers["lww"]).unwrap().property_values().into_iter();
        let values: BTreeMap<_, _> = values.filter_map(|(property, value)| Some((property, value?))).collect();
        assert_eq!(values, present.values, "{record}");
    }
}

#[test]
fn a_store_that_does_not_read_back_as_it_was_written_is_not_left() {
    let scratch = TempDir::new().unwrap();
    let to = scratch.path().join("store-0.10.sqlite");
    let old = fixture::survey("migrated");
    let mut conversion = Conversion::of(&old, &Minted::of_the_table().unwrap()).unwrap();
    // One more is counted than is made.
    conversion.expected.inventory.former_ids += 1;
    let made = make(
        &conversion,
        TemporaryFolder::beside(&to, "partial").unwrap(),
        Permissions::from_mode(0o600),
        &to,
        Stop::NEVER,
    );
    let Err(RunError::NewStore(NewStoreError::NotAsWritten(Differences(differences)))) = &made else {
        panic!("{made:?}")
    };
    assert!(matches!(&differences[..], [Difference::Count { .. }, Difference::Count { .. }]), "{differences:?}");
    assert_eq!(fs::read_dir(scratch.path()).unwrap().count(), 0);
}

#[test]
fn a_run_that_is_asked_to_end_while_it_writes_leaves_the_report_alone() {
    let (scratch, data, report) = copy_and_report("unmarked");
    let to = scratch.path().join("store-0.10.sqlite");
    let is_written = || everything_in(scratch.path()).keys().any(|path| path.ends_with("store-0.10.sqlite"));
    let stopped = convert_store(&data.join("store.sqlite"), &to, &report, Stop::when(&is_written));
    assert!(matches!(stopped, Err(RunError::NewStore(NewStoreError::Stopped(_)))), "{stopped:?}");
    assert_eq!(fs::read_dir(scratch.path()).unwrap().count(), 2, "the folder and the report");
}

#[test]
fn a_store_that_is_refused_and_one_whose_place_is_taken_leave_what_was_there() {
    let (scratch, data, report) = copy_and_report("unmigrated");
    let to = scratch.path().join("store-0.10.sqlite");
    assert!(matches!(convert_store(&data.join("store.sqlite"), &to, &report, Stop::NEVER), Err(RunError::Refused(_))));
    assert_eq!(files_of(&report).keys().collect::<Vec<_>>(), [REFUSALS, TEXT]);
    assert_eq!(fs::read_dir(scratch.path()).unwrap().count(), 2, "the folder and the report");

    Connection::open(&to).unwrap().execute_batch("CREATE TABLE a (b)").unwrap();
    let taken = fs::read(&to).unwrap();
    let again = convert_store(&data.join("store.sqlite"), &to, &scratch.path().join("another report"), Stop::NEVER);
    assert!(matches!(again, Err(RunError::Folder(FolderError::Exists(_)))));
    assert!(fs::read(&to).unwrap() == taken);
    assert_eq!(fs::read_dir(scratch.path()).unwrap().count(), 3);
}
