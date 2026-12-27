//! Small stores, written and then altered as a fault of the engine or of the import could have left them.

mod states;

use std::cell::Cell;

use ankurah::core::property::backend::{LWWBackend, PropertyBackend};
use ankurah::proto::StateBuffers;
use ankurah::{EntityId, Node, PermissiveAgent, PropertyId};
use rusqlite::params;
use tempfile::TempDir;

use super::*;
use crate::carry::added::{update, NewRecord};
use crate::carry::c8df01cc::made::Made;
use crate::carry::c8df01cc::shapes::{PropertyId as Old, Value};
use crate::carry::translation::plan::Plan;

/// A translation of a store with records in one component. In a new one they are three, of which the first has a
/// second event.
struct Small {
    scratch: TempDir,
    translation: Translation,
    added: Added,
    row_order: RowOrder,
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
        Self {
            scratch: TempDir::new().unwrap(),
            translation,
            added: Added::default(),
            row_order: RowOrder::default(),
            records,
            property,
        }
    }

    fn path(&self) -> PathBuf {
        self.scratch.path().join("new.sqlite")
    }

    fn new_id(&self, record: Id32) -> EntityId {
        self.translation.record_ids[&record]
    }

    /// All that it holds, counted from the events themselves.
    fn contents(&self) -> Contents<'_> {
        let events = self.translation.event_ids.len() + self.added.on_carried.len();
        let added = self.added.records().count();
        Contents {
            components: &[],
            translation: &self.translation,
            added: &self.added,
            row_order: &self.row_order,
            records: self.translation.records.len() + added,
            events: events + added,
        }
    }

    fn write(&self) -> Result<(), NewStoreError> {
        write(&self.path(), &self.contents(), Stop::NEVER)
    }

    /// Writes the store and does not read it back.
    fn write_unread(&self) {
        let (path, contents) = (self.path(), self.contents());
        let of_each_record = contents.of_each_record(&[]);
        log::without_a_warning(import::import(&path, &contents, &of_each_record, Stop::NEVER)).unwrap();
    }

    /// The order of rows in which every record stands where the translation has it.
    fn as_translated(&self) -> RowOrder {
        RowOrder { records: (0..self.translation.records.len()).collect(), contradicted: vec![] }
    }

    /// How often the writing of the store looks whether the run is to end, once it was seen to end at each look.
    fn stopped_at_every_look(&self) -> usize {
        let looks = Cell::new(0);
        let ending_at = |last: usize| {
            looks.set(0);
            let is_last = || looks.replace(looks.get() + 1) == last;
            let written = write(&self.path(), &self.contents(), Stop::when(&is_last));
            std::fs::remove_file(self.path()).unwrap();
            written
        };
        ending_at(usize::MAX).unwrap();
        let every = looks.get();
        for last in 0..every {
            assert!(matches!(ending_at(last), Err(NewStoreError::Stopped(_))));
            assert_eq!(looks.get(), last + 1);
        }
        every
    }

    /// The ids of the records in the one table, in the order of its rows.
    fn rows(&self) -> Vec<EntityId> {
        let store = Connection::open(self.path()).unwrap();
        let mut ids = store.prepare(r#"SELECT "id" FROM "berth" ORDER BY "rowid""#).unwrap();
        let ids = ids.query_map([], |row| row.get::<_, String>(0)).unwrap();
        ids.map(|id| EntityId::from_base64(id.unwrap()).unwrap()).collect()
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
        let (path, contents) = (self.path(), self.contents());
        let written = contents.of_each_record(&[]);
        let read_back = read_back::read_back(&path, &contents, &written, Stop::NEVER);
        match log::without_a_warning(read_back) {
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

#[test]
fn a_store_is_not_written_or_read_any_further_once_the_run_is_to_end() {
    let mut small = Small::new();
    small.row_order = small.as_translated();
    // One before each record is written, one before its rows are written anew, and one before it is read back.
    assert_eq!(small.stopped_at_every_look(), 3 * small.translation.records.len());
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
fn the_events_of_definitions_come_before_those_of_all_other_records() {
    let mut small = Small::new();
    let name = PropertyId::EntityId(small.new_id(small.property));
    let entries = [(name, Some(ankurah::Value::String("south".into())))].into();
    let components = small.translation.records.last().unwrap().present().components.into_iter().collect();
    small.added.in_order = vec![NewRecord { entries, text: None, components }.creation([1; 32], 9).unwrap()];
    let contents = small.contents();
    let of_each_record = contents.of_each_record(&[]);
    assert_eq!(of_each_record.len(), contents.records);
    assert!(of_each_record.is_sorted_by_key(|events| !is_definition(events[0])));
    let definitions = of_each_record.iter().filter(|events| is_definition(events[0])).count();
    assert_eq!(definitions, contents.records - small.records.len() - 1);
}

/// Whoever counts what there is to be counts it otherwise than by the events that are written.
#[test]
fn a_store_that_holds_all_that_was_written_and_not_as_much_as_was_counted_is_refused() {
    let small = Small::new();
    let contents = small.contents();
    let more = Contents { records: contents.records + 1, events: contents.events + 2, ..contents };
    let written = write(&small.path(), &more, Stop::NEVER);
    let Err(NewStoreError::NotAsWritten(Differences(differences))) = &written else { panic!("{written:?}") };
    let [Difference::Count { what: "records", .. }, Difference::Count { what: "events", stored, expected }] =
        differences[..]
    else {
        panic!("{differences:?}")
    };
    assert_eq!(stored + 2, expected);
}

#[test]
fn a_store_that_lacks_a_record_is_told_of_with_the_record_and_the_count() {
    let small = Small::new();
    let lacking = small.new_id(small.records[1]);
    let differences = small.differences(|store| {
        store.execute(r#"DELETE FROM "_ankurah_entity" WHERE "id" = ?"#, [lacking.to_base64()]).unwrap();
    });
    let [Difference::NotRead { record, error: _ }, Difference::Count { what: "records", stored, expected }] =
        differences[..]
    else {
        panic!("{differences:?}")
    };
    assert_eq!((record, stored + 1), (lacking, expected));
}

#[test]
fn a_store_that_lacks_an_event_is_told_of_with_its_record_and_the_count() {
    let small = Small::new();
    let of = small.new_id(small.records[0]);
    let differences = small.differences(|store| {
        let creation_stays = r#"DELETE FROM "_ankurah_event" WHERE "entity_id" = ?1 AND "id" <> ?1"#;
        assert_eq!(store.execute(creation_stays, [of.to_base64()]).unwrap(), 1);
    });
    let [Difference::Events { record }, Difference::Count { what: "events", stored, expected }] = differences[..]
    else {
        panic!("{differences:?}")
    };
    assert_eq!((record, stored + 1), (of, expected));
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
    small.write_unread();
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

// ---- What `write` itself does with what it finds ----

/// Writes `small`, and calls `at` each time that the run looks whether it is to end, with how many looks there
/// were before.
fn write_with(small: &Small, at: impl Fn(usize)) -> Result<(), NewStoreError> {
    let looks = Cell::new(0);
    let look = || {
        at(looks.replace(looks.get() + 1));
        false
    };
    write(&small.path(), &small.contents(), Stop::when(&look))
}

/// The last look of a run that ends well, which comes while the store is read back.
fn last_look(small: &Small) -> usize {
    let last = Cell::new(0);
    write_with(small, |look| last.set(look)).unwrap_or_else(|error| panic!("{error}"));
    std::fs::remove_file(small.path()).unwrap();
    last.get()
}

#[test]
fn a_store_that_something_opens_while_it_is_read_back_is_refused_since_it_is_not_one_file() {
    let small = Small::new();
    let (last, open) = (last_look(&small), Cell::new(None));
    let written = write_with(&small, |look| {
        if look == last {
            let store = Connection::open(small.path()).unwrap();
            store.execute_batch(r#"SELECT count(*) FROM "_ankurah_entity""#).unwrap();
            open.set(Some(store));
        }
    });
    assert!(open.take().is_some());
    assert!(
        matches!(&written, Err(NewStoreError::NotOneFile(beside)) if beside.starts_with(small.scratch.path())),
        "{written:?}"
    );
}

#[test]
fn a_warning_refuses_the_store_whether_it_comes_while_the_store_is_written_or_while_it_is_read_back() {
    let small = Small::new();
    for nth in [0, last_look(&small)] {
        let written = write_with(&small, |look| {
            if look == nth {
                tracing::warn!("it is passed over");
            }
        });
        std::fs::remove_file(small.path()).unwrap();
        assert!(matches!(&written, Err(NewStoreError::Warned(warnings)) if warnings.len() == 1), "{nth}: {written:?}");
    }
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
