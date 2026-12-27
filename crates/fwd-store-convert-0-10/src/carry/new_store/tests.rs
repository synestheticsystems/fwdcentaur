//! Small stores, and what writing one whole does with what it meets.

mod closing;
mod differences;
mod rows;
mod states;

use std::cell::Cell;
use std::collections::BTreeMap;

use ankurah::core::property::backend::PropertyBackend;
use ankurah::proto::StateBuffers;
use ankurah::{EntityId, PropertyId};
use rusqlite::params;
use tempfile::TempDir;

use super::*;
use crate::carry::added::NewRecord;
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

    /// What each record of the store holds in each backend.
    fn states(&self) -> BTreeMap<EntityId, StateBuffers> {
        let store = Connection::open(self.path()).unwrap();
        let mut states = store.prepare(r#"SELECT "id", "state_buffer" FROM "_ankurah_entity""#).unwrap();
        let states = states.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, Vec<u8>>(1)?))).unwrap();
        let decoded = |(id, buffers): (String, Vec<u8>)| {
            (EntityId::from_base64(id).unwrap(), StateBuffers(bincode::deserialize(&buffers).unwrap()))
        };
        states.map(|state| decoded(state.unwrap())).collect()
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
