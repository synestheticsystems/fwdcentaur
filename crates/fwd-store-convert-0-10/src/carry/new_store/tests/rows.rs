//! What the rows of a table hold, and the order that they stand in.

use ankurah::core::property::backend::LWWBackend;

use super::*;
use crate::carry::added::update;
use crate::carry::c8df01cc::made::{add, batch, change, set};

/// Two events of one generation are told apart by their ids, which are others in the new store. Where the later
/// write or the only one gives a value, that changes nothing.
#[test]
fn a_record_keeps_its_values_where_two_events_followed_the_same_one() {
    let mut made = Made::with_a_root();
    let (berth, name) = made.component("berth", "name");
    let keeper = made.property(berth, "keeper", "lww", "string");
    let string = |string: &str| Some(Value::String(string.into()));
    let mut parted = |of_the_other: Old| {
        let record = made.record(&[berth], &[(name, string("north")), (keeper, string("mira"))]);
        let creation = made.head(&record);
        made.update_after(creation.clone(), record, &[], &[(name, string("east"))]);
        made.update_after(creation, record, &[], &[(of_the_other, string("wren"))]);
        record
    };
    let [two_last_events, joined] = [parted(keeper), parted(name)];
    made.update(joined, &[], &[(name, string("west"))]);
    let small = Small::of(made, vec![two_last_events, joined], name);
    small.write().unwrap_or_else(|error| panic!("{error}"));

    let store = Connection::open(small.path()).unwrap();
    let mut rows = store.prepare(r#"SELECT "name", "keeper" FROM "berth" ORDER BY "rowid""#).unwrap();
    let rows = rows.query_map([], |row| Ok([row.get(0)?, row.get(1)?])).unwrap();
    let rows: Vec<[String; 2]> = rows.map(Result::unwrap).collect();
    assert_eq!(rows, [["east", "wren"], ["west", "mira"]]);
}

/// In one of these stores the value that stands was written first, and in the other last. The order of the import
/// is the same in both.
#[test]
fn a_value_that_stands_by_its_events_id_stands_in_the_new_store() {
    let tied = |nth: usize| {
        let mut made = Made::with_a_root();
        let (berth, name) = made.component("berth", "name");
        let record = made.record(&[berth], &[(name, Some(Value::String("north".into())))]);
        let creation = made.head(&record);
        let first = format!("east {nth}");
        for side in [&first, "west"] {
            made.update_after(creation.clone(), record, &[], &[(name, Some(Value::String(side.into())))]);
        }
        let survey = made.survey().unwrap();
        let Some(Value::String(stands)) = survey.record(&record).unwrap().value(&name) else { panic!("no string") };
        let (stands, is_the_first) = (stands.clone(), *stands == first);
        let plan = Plan { not_carried: [(made.root, "system root")].into(), ..Plan::default() };
        // The new ids fall as they fall, and a store in which they turn the value is refused.
        let is_carried = Translation::of(&survey, &plan).is_ok();
        is_carried.then(|| (is_the_first, stands, Small::of(made, vec![record], name)))
    };
    for written_first in [true, false] {
        let mut stores = (0..64).filter_map(tied);
        let (_, stands, small) = stores.find(|(is_the_first, ..)| *is_the_first == written_first).expect("one of many");
        small.write().unwrap_or_else(|error| panic!("{error}"));
        let store = Connection::open(small.path()).unwrap();
        let name: String = store.query_row(r#"SELECT "name" FROM "berth""#, [], |row| row.get(0)).unwrap();
        assert_eq!(name, stands);
    }
}

/// The events are carried with every write in its place, so that it is the engine alone that says which one stands.
#[test]
fn of_several_writes_of_a_value_in_one_event_the_last_stands_in_the_new_store() {
    let mut made = Made::with_a_root();
    let (berth, name) = made.component("berth", "name");
    let string = |string: &str| Some(Value::String(string.into()));
    let two_changes = |one, other| batch("lww", vec![change(&[(name, one)]), change(&[(name, other)])]);
    let in_two_batches =
        made.record_of(vec![two_changes(string("north"), string("east")), set(&[(name, string("west"))]), add(berth)]);
    let cleared = made.record(&[berth], &[(name, string("south"))]);
    made.update_of(cleared, vec![two_changes(string("south by east"), None)]);
    let small = Small::of(made, vec![in_two_batches, cleared], name);
    small.write().unwrap_or_else(|error| panic!("{error}"));

    let states = small.states();
    let property = PropertyId::EntityId(small.new_id(small.property));
    let in_the_state = |record: &Id32| {
        let values = LWWBackend::from_state_buffer(&states[&small.new_id(*record)]["lww"]).unwrap().property_values();
        values[&property].clone()
    };
    let west = ankurah::Value::String("west".into());
    assert_eq!(small.records.iter().map(in_the_state).collect::<Vec<_>>(), [Some(west), None]);
    let store = Connection::open(small.path()).unwrap();
    let mut names = store.prepare(r#"SELECT "name" FROM "berth" ORDER BY "rowid""#).unwrap();
    let names = names.query_map([], |row| row.get(0)).unwrap();
    assert_eq!(names.map(Result::unwrap).collect::<Vec<Option<String>>>(), [Some("west".into()), None]);
}

#[test]
fn the_rows_of_a_table_come_to_stand_in_the_order_that_is_given() {
    let mut small = Small::new();
    let places = |record: &Id32| small.translation.records.iter().position(|of| of.old == *record).unwrap();
    let [north, east, west] = [0, 1, 2].map(|nth| places(&small.records[nth]));
    small.row_order = RowOrder { records: vec![west, north, east], contradicted: vec![] };
    small.write().unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(small.rows(), [west, north, east].map(|nth| small.translation.records[nth].new));
}

/// Ankurah writes the records of one transaction in the order of their ids.
#[test]
fn what_is_added_stands_after_what_is_carried_and_what_has_an_order_stands_in_it() {
    let mut small = Small::new();
    let name = PropertyId::EntityId(small.new_id(small.property));
    let carried: Vec<EntityId> = small.records.iter().map(|record| small.new_id(*record)).collect();
    let berth = small.translation.records.iter().find(|record| record.old == small.records[0]).unwrap();
    let components: Vec<_> = berth.present().components.into_iter().collect();
    let entries = |name_of_it: &str| [(name, Some(ankurah::Value::String(name_of_it.into())))].into();
    small.added.on_carried = [(berth.new, update(berth, &entries("due north"), [1; 32], 9).unwrap())].into();
    let made = |nonce: u8| {
        let record = NewRecord { entries: entries("south"), text: None, components: components.clone() };
        record.creation([nonce; 32], 9).unwrap()
    };
    let mut in_order: Vec<Event> = (2..6).map(made).collect();
    in_order.sort_by_key(|event| std::cmp::Reverse(event.entity_id));
    small.added.in_order = in_order;
    small.added.in_any_order = (6..9).map(made).collect();

    small.write().unwrap_or_else(|error| panic!("{error}"));
    let rows = small.rows();
    assert_eq!(rows[..3], carried);
    let ids = |events: &[Event]| events.iter().map(|event| event.entity_id).collect::<Vec<_>>();
    assert_eq!(rows[3..7], ids(&small.added.in_order));
    let last: std::collections::BTreeSet<EntityId> = rows[7..].iter().copied().collect();
    assert_eq!(last, ids(&small.added.in_any_order).into_iter().collect());
    let store = Connection::open(small.path()).unwrap();
    let of_the_first = r#"SELECT "name" FROM "berth" WHERE "rowid" = (SELECT min("rowid") FROM "berth")"#;
    let name: String = store.query_row(of_the_first, [], |row| row.get(0)).unwrap();
    assert_eq!(name, "due north");
}

#[test]
fn every_record_is_written_where_those_in_any_order_are_more_than_one_transaction_takes() {
    let mut small = Small::new();
    let name = PropertyId::EntityId(small.new_id(small.property));
    let berth = small.translation.records.iter().find(|record| record.old == small.records[0]).unwrap();
    let components: Vec<_> = berth.present().components.into_iter().collect();
    let made = |nonce: u16| {
        let entries = [(name, Some(ankurah::Value::String("south".into())))].into();
        let mut nonces = [0; 32];
        nonces[..2].copy_from_slice(&nonce.to_le_bytes());
        NewRecord { entries, text: None, components: components.clone() }.creation(nonces, 9).unwrap()
    };
    small.added.in_any_order = (0..501).map(made).collect();
    small.write().unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(small.rows().len(), small.records.len() + 501);
}
