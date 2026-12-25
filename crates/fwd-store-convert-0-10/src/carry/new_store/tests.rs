//! Small stores, written and then altered as a fault of the engine or of the import could have left them.

use ankurah::core::property::backend::{LWWBackend, PropertyBackend};
use ankurah::proto::StateBuffers;
use ankurah::{EntityId, Node, PermissiveAgent, PropertyId};
use rusqlite::params;
use tempfile::TempDir;

use super::*;
use crate::carry::c8df01cc::made::Made;
use crate::carry::c8df01cc::shapes::{PropertyId as Old, Value};
use crate::carry::plan::Plan;

/// A translation of a store with records in one component. In a new one they are three, of which the first has a
/// second event.
struct Small {
    scratch: TempDir,
    translation: Translation,
    /// The old ids of its records.
    records: Vec<Id32>,
    property: Id32,
}

impl Small {
    fn new() -> Self {
        let mut made = Made::with_a_root();
        let (berth, name) = made.component("berth", "name");
        let named = |name_of_it: &str| [(name, Some(Value::String(name_of_it.into())))];
        let records = ["north", "east", "west"].map(|side| made.record(&[berth], &named(side)));
        made.update(records[0], &[], &named("north by east"));
        Self::of(made, records.into(), name)
    }

    fn of(made: Made, records: Vec<Id32>, property: Old) -> Self {
        let plan = Plan { not_carried: [(made.root, "system root")].into(), ..Plan::default() };
        let translation = Translation::of(&made.survey().unwrap(), &plan).unwrap();
        let Old::EntityId(property) = property else { panic!("a property of Ankurah's own") };
        Self { scratch: TempDir::new().unwrap(), translation, records, property }
    }

    fn path(&self) -> PathBuf {
        self.scratch.path().join("new.sqlite")
    }

    fn new_id(&self, record: Id32) -> EntityId {
        self.translation.record_ids[&record]
    }

    fn write(&self) -> Result<(), NewStoreError> {
        write(&self.path(), &[], &self.translation, &RowOrder::default())
    }

    /// What is found wrong with the store once `alter` has changed it.
    fn differences(&self, alter: impl FnOnce(&Connection)) -> Vec<Difference> {
        self.write().unwrap();
        let store = Connection::open(self.path()).unwrap();
        register_id_bytes(&store).unwrap();
        alter(&store);
        drop(store);
        self.not_as_written()
    }

    /// What is found wrong with the store as it stands.
    fn not_as_written(&self) -> Vec<Difference> {
        match log::without_a_warning(read_back::read_back(&self.path(), &written(&[], &self.translation))) {
            Err(NewStoreError::NotAsWritten(Differences(differences))) => differences,
            other => panic!("{other:?}"),
        }
    }

    /// As `differences`, where it is one.
    fn difference(&self, alter: impl FnOnce(&Connection)) -> Difference {
        let mut differences = self.differences(alter);
        assert_eq!(differences.len(), 1, "{differences:?}");
        differences.remove(0)
    }
}

#[test]
fn a_store_that_is_written_is_one_file_in_which_every_record_stands() {
    let small = Small::new();
    small.write().unwrap_or_else(|error| panic!("{error}"));
    let there: Vec<_> =
        std::fs::read_dir(small.scratch.path()).unwrap().map(|file| file.unwrap().file_name()).collect();
    assert_eq!(there, ["new.sqlite"]);
    let store = Connection::open(small.path()).unwrap();
    let names: Vec<String> = {
        let mut names = store.prepare(r#"SELECT "name" FROM "berth" ORDER BY "rowid""#).unwrap();
        let names = names.query_map([], |row| row.get(0)).unwrap();
        names.map(Result::unwrap).collect()
    };
    assert_eq!(names, ["north by east", "east", "west"]);
}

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

#[test]
fn the_rows_of_a_table_come_to_stand_in_the_order_that_is_given() {
    let small = Small::new();
    let places = |record: &Id32| small.translation.records.iter().position(|of| of.old == *record).unwrap();
    let [north, east, west] = [0, 1, 2].map(|nth| places(&small.records[nth]));
    let row_order = RowOrder { records: vec![west, north, east], contradicted: vec![] };
    write(&small.path(), &[], &small.translation, &row_order).unwrap();
    let store = Connection::open(small.path()).unwrap();
    let mut ids = store.prepare(r#"SELECT "id" FROM "berth" ORDER BY "rowid""#).unwrap();
    let ids: Vec<String> = ids.query_map([], |row| row.get(0)).unwrap().map(Result::unwrap).collect();
    assert_eq!(ids, [west, north, east].map(|nth| small.translation.records[nth].new.to_base64()));
}

#[test]
fn a_store_that_lacks_a_record_is_told_of_with_the_record_and_the_count() {
    let small = Small::new();
    let lacking = small.new_id(small.records[1]);
    let differences = small.differences(|store| {
        store.execute(r#"DELETE FROM "_ankurah_entity" WHERE "id" = ?"#, [lacking.to_base64()]).unwrap();
    });
    let [Difference::NotRead { record, error: _ }, Difference::Count { what: "records", stored, written }] =
        differences[..]
    else {
        panic!("{differences:?}")
    };
    assert_eq!((record, stored + 1), (lacking, written));
}

#[test]
fn a_store_that_lacks_an_event_is_told_of_with_its_record_and_the_count() {
    let small = Small::new();
    let of = small.new_id(small.records[0]);
    let differences = small.differences(|store| {
        let creation_stays = r#"DELETE FROM "_ankurah_event" WHERE "entity_id" = ?1 AND "id" <> ?1"#;
        assert_eq!(store.execute(creation_stays, [of.to_base64()]).unwrap(), 1);
    });
    let [Difference::Events { record }, Difference::Count { what: "events", stored, written }] = differences[..] else {
        panic!("{differences:?}")
    };
    assert_eq!((record, stored + 1), (of, written));
}

#[test]
fn a_record_that_nobody_wrote_is_counted() {
    let small = Small::new();
    let difference = small.difference(|store| {
        let another = EntityId::from_bytes([7; 32]).to_base64();
        let copy = r#"INSERT INTO "_ankurah_entity" SELECT ?, "state_buffer", "head", "attestations" FROM "_ankurah_entity" LIMIT 1"#;
        store.execute(copy, [another]).unwrap();
    });
    assert!(matches!(difference, Difference::Count { what: "records", .. }), "{difference}");
}

/// Each is a state that the engine reads without an error, or refuses to decode only once it is used.
#[test]
fn a_state_that_is_not_what_its_events_give_is_told_of_by_what_is_wrong_with_it() {
    let small = Small::new();
    let (record, another) = (small.new_id(small.records[0]), small.new_id(small.records[1]));
    let taken_from_another = |column: &str| {
        let take = format!(
            r#"UPDATE "_ankurah_entity" SET "{column}" = (SELECT "{column}" FROM "_ankurah_entity" WHERE "id" = ?2) WHERE "id" = ?1"#
        );
        small.difference(|store| {
            store.execute(&take, params![record.to_base64(), another.to_base64()]).unwrap();
        })
    };
    assert!(matches!(taken_from_another("head"), Difference::Head { record: of } if of == record));
    std::fs::remove_file(small.path()).unwrap();
    let property = PropertyId::EntityId(small.new_id(small.property));
    let writer = taken_from_another("state_buffer");
    assert!(matches!(writer, Difference::Writer { record: of, property: under } if (of, under) == (record, property)));

    std::fs::remove_file(small.path()).unwrap();
    let in_none = small.difference(|store| {
        store.execute(r#"DELETE FROM "_ankurah_entity_model" WHERE "entity_id" = ?"#, [record.to_base64()]).unwrap();
    });
    assert!(matches!(in_none, Difference::Components { record: of } if of == record));

    for backend in [LWWBackend::property_backend_name(), "yrs", "a third"] {
        std::fs::remove_file(small.path()).unwrap();
        let buffers = StateBuffers([(backend.to_owned(), vec![0xff])].into());
        let undecoded = small.difference(|store| {
            let buffers = bincode::serialize(&buffers.0).unwrap();
            let give = r#"UPDATE "_ankurah_entity" SET "state_buffer" = ? WHERE "id" = ?"#;
            store.execute(give, params![buffers, record.to_base64()]).unwrap();
        });
        assert!(matches!(&undecoded, Difference::State { backend: of, .. } if of == backend), "{undecoded}");
    }
}

/// The engine names a table and its columns once and for good: here by the ids, since no definition was there
/// when the first record came.
#[test]
fn a_table_and_a_column_that_are_named_by_an_id_are_told_of() {
    let small = Small::new();
    let of_the_records = small.translation.records.iter().filter(|record| small.records.contains(&record.old));
    let creations: Vec<_> = of_the_records.map(|record| record.events[0].new.clone().into()).collect();
    let before_the_definitions = async {
        let node = Node::new_durable(std::sync::Arc::new(open(&small.path()).await?), PermissiveAgent::new());
        node.wait_ready().await?;
        node.import_events(&creations).await.unwrap();
        Ok(())
    };
    log::without_a_warning(before_the_definitions).unwrap();
    log::without_a_warning(import::import(&small.path(), &[], &small.translation, &RowOrder::default())).unwrap();
    let differences = small.not_as_written();
    let [Difference::ColumnNamedByAnId { table, column }, Difference::TableNamedByAnId(named)] = &differences[..]
    else {
        panic!("{differences:?}")
    };
    assert!(table == named && table.starts_with("m_") && column.starts_with("p_"), "{table}, {column}");
}

#[test]
fn a_store_that_something_still_has_open_is_not_done_with() {
    let small = Small::new();
    small.write().unwrap();
    let open = Connection::open(small.path()).unwrap();
    open.execute_batch(r#"SELECT count(*) FROM "_ankurah_entity""#).unwrap();
    let left = close(&small.path());
    assert!(
        matches!(&left, Err(NewStoreError::NotOneFile(beside)) if beside.starts_with(small.scratch.path())),
        "{left:?}"
    );
    drop(open);
    close(&small.path()).unwrap();
}

#[test]
fn a_store_that_sqlite_finds_damaged_is_refused_with_what_it_finds() {
    let small = Small::new();
    small.write().unwrap();
    let store = Connection::open(small.path()).unwrap();
    let not_as_declared = r#"CREATE TABLE "a" ("b"); INSERT INTO "a" VALUES (NULL); PRAGMA writable_schema = ON;
        UPDATE "sqlite_schema" SET "sql" = 'CREATE TABLE "a" ("b" NOT NULL)' WHERE "name" = 'a';"#;
    store.execute_batch(not_as_declared).unwrap();
    drop(store);
    let damaged = close(&small.path());
    assert!(matches!(&damaged, Err(NewStoreError::Damaged(found)) if found == &["NULL value in a.b"]), "{damaged:?}");
}
