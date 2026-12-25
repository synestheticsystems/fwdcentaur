//! The fixture's store and the one that it was carried over to, both as files. The second was made by the program
//! that carries stores over and not by the tests, so it shows whether that program and the judge read the rules
//! alike. A test makes one thing wrong in a copy, with all that follows from it or in a row alone, and has the two
//! copies judged as the program judges them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use rusqlite::Connection;
use tempfile::TempDir;

use crate::carried::{fixture_folder, Events, OLD, TABLE};
use crate::comparison::{compare, Pairing, Stage};
use crate::findings::{Check, Findings, Side};
use crate::folder::OLD_STORE;
use crate::judgement::{judge_stores, Judgement};
use crate::store::{
    read, Event, Former, Id, Operation, Places, Published, Record, Store, StoreFile, StoreWriter, Value, Writing,
};

/// The store that every record of the fixture's was carried to, and to which nothing was added yet but the
/// Commons' definitions.
pub static NEW: LazyLock<Store> = LazyLock::new(|| {
    let mut findings = Findings::default();
    let store = read::<Published>(&StoreFile::open(&new_file()).unwrap(), Side::New, &mut findings).unwrap();
    assert!(findings.are_none(), "{:?}", findings.into_parts().0);
    store
});

static PAIRING: LazyLock<Pairing> =
    LazyLock::new(|| compare(&OLD, &NEW, &TABLE, Stage::Carried, &mut Findings::default()).pairing);

fn new_file() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/carried/store-0.10.sqlite")
}

/// What an old record or an old event has become.
pub fn became(old: Id) -> Id {
    PAIRING.events[&old]
}

/// The checks that do not hold once `change` is made to the new store's events.
pub fn faults_after(change: impl FnOnce(&mut Events)) -> BTreeSet<Check> {
    let pair = PairOfFiles::copied();
    pair.change_new(change);
    pair.faults()
}

/// The checks that do not hold once `sql` was run on the new store.
pub fn faults_after_sql(sql: &str) -> BTreeSet<Check> {
    let pair = PairOfFiles::copied();
    pair.run_on_new(sql);
    pair.faults()
}

/// A copy of each of the two files, for one test to change.
pub struct PairOfFiles {
    folder: TempDir,
}

impl PairOfFiles {
    pub fn copied() -> Self {
        let pair = Self { folder: tempfile::tempdir().unwrap() };
        std::fs::copy(fixture_folder("migrated").join(OLD_STORE), pair.old_path()).unwrap();
        std::fs::copy(new_file(), pair.new_path()).unwrap();
        pair
    }

    fn old_path(&self) -> PathBuf {
        self.folder.path().join("old.sqlite")
    }

    fn new_path(&self) -> PathBuf {
        self.folder.path().join("new.sqlite")
    }

    pub fn change_old(&self, change: impl FnOnce(&mut Events)) {
        change_events::<Former>(&self.old_path(), &OLD, change);
    }

    pub fn change_new(&self, change: impl FnOnce(&mut Events)) {
        change_events::<Published>(&self.new_path(), &NEW, change);
    }

    /// Changes what records of the new store hold at present, and their rows with it, while their events stay.
    pub fn change_new_states(&self, change: impl FnOnce(&mut Store)) {
        let mut changed = Events::of(&NEW).store();
        change(&mut changed);
        rewrite::<Published>(&self.new_path(), &NEW, &changed, &BTreeMap::new());
    }

    pub fn run_on_new(&self, sql: &str) {
        let before = std::fs::read(self.new_path()).unwrap();
        Connection::open(self.new_path()).unwrap().execute_batch(sql).unwrap();
        assert!(std::fs::read(self.new_path()).unwrap() != before, "{sql} changes nothing");
    }

    pub fn judged(&self) -> Judgement {
        let [old, new] = [self.old_path(), self.new_path()].map(|path| StoreFile::open(&path).unwrap());
        judge_stores(&old, &new, &TABLE).unwrap()
    }

    pub fn faults(&self) -> BTreeSet<Check> {
        self.judged().failed_checks().into_keys().collect()
    }
}

/// Makes `change` to the events of the store in `path`, and has all that follows from it follow: the ids, what
/// names them, the states and the rows. No row of a record that this does not touch is written.
fn change_events<F: Writing>(path: &Path, before: &Store, change: impl FnOnce(&mut Events)) {
    let mut events = Events::of(before);
    change(&mut events);
    let renamed = give_ids::<F>(&mut events.events);
    rewrite::<F>(path, before, &events.store(), &renamed);
}

/// Gives each event the id of what it says now, and says which id each has become. An id is part of what a
/// child or a reference says, so this ends when none is left that another follows from.
fn give_ids<F: Writing>(events: &mut [Event]) -> BTreeMap<Id, Id> {
    let given: Vec<Id> = events.iter().map(|event| event.id).collect();
    loop {
        let ids = events.iter().map(|event| (event.id, Id::from_text(&F::event_row(event).id).unwrap()));
        let renamed: BTreeMap<Id, Id> = ids.filter(|(given, id)| given != id).collect();
        if renamed.is_empty() {
            return given.into_iter().zip(events.iter().map(|event| event.id)).collect();
        }
        for event in &mut *events {
            rename(event, &renamed);
        }
    }
}

/// Has an event name records and events by the ids they have now. No test gives a definition another id, so
/// the keys of values and texts and the components stay.
fn rename(event: &mut Event, renamed: &BTreeMap<Id, Id>) {
    let now = |id: &mut Id| *id = *renamed.get(id).unwrap_or(id);
    now(&mut event.id);
    now(&mut event.record);
    event.hash = event.id;
    event.parents.iter_mut().for_each(|(_, parent)| now(parent));
    event.parents.sort_by_key(|(_, parent)| *parent);
    for operation in &mut event.operations {
        let Operation::Changes(changes) = operation else { continue };
        for value in changes.iter_mut().flat_map(|entries| entries.values_mut()).flatten() {
            match value {
                Value::Reference(id) => now(id),
                Value::Json(json) => rename_in_json(json, renamed),
                _ => {}
            }
        }
    }
}

fn rename_in_json(json: &mut serde_json::Value, renamed: &BTreeMap<Id, Id>) {
    match json {
        serde_json::Value::String(text) => {
            if let Some(id) = Id::from_text(text).and_then(|id| renamed.get(&id)) {
                *text = id.to_string();
            }
        }
        serde_json::Value::Array(items) => items.iter_mut().for_each(|item| rename_in_json(item, renamed)),
        serde_json::Value::Object(members) => {
            members.values_mut().for_each(|member| rename_in_json(member, renamed));
        }
        _ => {}
    }
}

/// Writes every record of `after` that is not as it was, in the place of the one that it was.
fn rewrite<F: Writing>(path: &Path, before: &Store, after: &Store, renamed: &BTreeMap<Id, Id>) {
    let is_the_same = |id: &Id| match (before.records.get(id), after.records.get(id)) {
        (Some(was), Some(is)) => {
            before.events_of(was).map(|event| event.id).eq(after.events_of(is).map(|event| event.id))
                && holds_the_same(was, is)
        }
        _ => false,
    };
    let writer = StoreWriter::<F>::open(path);
    let mut places: BTreeMap<Id, Places> = BTreeMap::new();
    for (id, record) in before.records.iter().filter(|(id, _)| !is_the_same(id)) {
        places.insert(*renamed.get(id).unwrap_or(id), writer.remove_record(*id, record));
    }
    for id in after.records.keys().filter(|id| !is_the_same(id)) {
        writer.write_record(after, *id, places.get(id).unwrap_or(&Places::new()));
    }
}

fn holds_the_same(was: &Record, is: &Record) -> bool {
    match (&was.state, &is.state) {
        (Some(was), Some(is)) => (&was.head, &was.values, &was.edit) == (&is.head, &is.values, &is.edit),
        (was, is) => was.is_none() && is.is_none(),
    }
}
