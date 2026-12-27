//! The fixture's data folder and the one that was made of it. The second was made by the program that carries a
//! store over and not by the tests, so it shows whether that program and the judge read the rules alike. A test
//! makes one thing wrong in a copy, with all that follows from it or in a row or a file alone, and has the two
//! copies judged as the program judges them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use rusqlite::Connection;
use tempfile::TempDir;

use crate::comparison::{compare, Pairing};
use crate::findings::{Check, Findings, Side};
use crate::folder::{DataFolder, NEW_STORE, OLD_STORE};
use crate::judgement::{judge, Judgement};
use crate::store::{
    read, Component, Event, Id, NewFormat, OldFormat, Operation, Record, RowPlaces, Store, StoreFile, StoreWriter,
    TextChange, Value, Writing,
};
use crate::test_stores::carried::{fixture_folder, Events, OLD, TABLE};

/// The store that the fixture's was carried over to.
pub static NEW: LazyLock<Store> =
    LazyLock::new(|| read_store::<NewFormat>(&fixture_folder("converted").join(NEW_STORE), Side::New));

static PAIRING: LazyLock<Pairing> = LazyLock::new(|| compare(&OLD, &NEW, &TABLE, &mut Findings::default()).pairing);

fn read_store<F: Writing>(path: &Path, side: Side) -> Store {
    let mut findings = Findings::default();
    let store = read::<F>(&StoreFile::open(path).unwrap(), side, &mut findings).unwrap();
    assert!(findings.are_none(), "{:?}", findings.into_parts().0);
    store
}

/// What an old record or an old event has become.
pub fn became(old: Id) -> Id {
    PAIRING.events[&old]
}

/// The checks that do not hold once `change` is made to the new store's events.
pub fn faults_after(change: impl FnOnce(&mut Events)) -> BTreeSet<Check> {
    let pair = PairOfFolders::copied();
    pair.change_new(change);
    pair.faults()
}

/// The checks that do not hold once `sql` was run on the new store.
pub fn faults_after_sql(sql: &str) -> BTreeSet<Check> {
    let pair = PairOfFolders::copied();
    run_sql(&pair.new_store(), sql);
    pair.faults()
}

/// Runs `sql` on the store in `path`, which it must change.
pub fn run_sql(path: &Path, sql: &str) {
    let before = std::fs::read(path).unwrap();
    Connection::open(path).unwrap().execute_batch(sql).unwrap();
    assert!(std::fs::read(path).unwrap() != before, "{sql} changes nothing");
}

/// A copy of each of the two folders, for one test to change.
pub struct PairOfFolders {
    pub old: PathBuf,
    pub new: PathBuf,
    _scratch: TempDir,
}

impl PairOfFolders {
    pub fn copied() -> Self {
        let scratch = tempfile::tempdir().unwrap();
        let [old, new] = [("migrated", "old"), ("converted", "new")].map(|(folder, name)| {
            let copy = scratch.path().join(name);
            copy_folder(&fixture_folder(folder), &copy);
            copy
        });
        Self { old, new, _scratch: scratch }
    }

    pub fn old_store(&self) -> PathBuf {
        self.old.join(OLD_STORE)
    }

    pub fn new_store(&self) -> PathBuf {
        self.new.join(NEW_STORE)
    }

    /// Changes the old store's events, and has the new store's former ids lead from the ids that the old records
    /// have for it. What else the new store holds stays.
    pub fn change_old(&self, change: impl FnOnce(&mut Events)) {
        let renamed = change_events::<OldFormat>(&self.old_store(), Side::Old, change);
        let renamed = renamed.iter().filter(|(was, is)| was != is).map(|(was, is)| (was.to_string(), is.to_string()));
        let renamed: Vec<(String, String)> = renamed.collect();
        if renamed.is_empty() {
            return;
        }
        let former_id = Component::Defined(became(OLD.catalog.labelled("formerid").next().unwrap()));
        self.change_new(|new| {
            let former_ids = new.events.iter_mut().filter(|event| event.memberships().any(|is_in| is_in == former_id));
            for operation in former_ids.flat_map(|event| &mut event.operations) {
                let Operation::Edits(edits) = operation else { continue };
                for edit in edits {
                    if let Some(edit_now) = replaced(edit, &renamed) {
                        *edit = edit_now;
                    }
                }
            }
        });
    }

    pub fn change_new(&self, change: impl FnOnce(&mut Events)) {
        change_events::<NewFormat>(&self.new_store(), Side::New, change);
    }

    /// Changes what records of the new store hold at present, and their rows with it, while their events stay.
    pub fn change_new_states(&self, change: impl FnOnce(&mut Store)) {
        let mut changed = Events::of(&NEW).store();
        change(&mut changed);
        rewrite::<NewFormat>(&self.new_store(), &NEW, &changed, &BTreeMap::new());
    }

    pub fn judged(&self) -> Judgement {
        let (old, new) = self.read();
        judge(&old, &new, &TABLE).unwrap()
    }

    pub fn read(&self) -> (DataFolder, DataFolder) {
        (DataFolder::read(&self.old, Side::Old).unwrap(), DataFolder::read(&self.new, Side::New).unwrap())
    }

    pub fn faults(&self) -> BTreeSet<Check> {
        self.judged().failed_checks().into_keys().collect()
    }
}

fn copy_folder(from: &Path, to: &Path) {
    std::fs::create_dir(to).unwrap();
    std::fs::set_permissions(to, std::fs::metadata(from).unwrap().permissions()).unwrap();
    for entry in std::fs::read_dir(from).unwrap().map(Result::unwrap) {
        let to = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_folder(&entry.path(), &to);
        } else {
            std::fs::copy(entry.path(), to).unwrap();
        }
    }
}

/// The same edit with the second word of each pair where the first stood, the two of one length; none where the
/// edit has no such word.
pub fn replaced(edit: &TextChange, words: &[(String, String)]) -> Option<TextChange> {
    let mut bytes = edit.bytes.clone();
    for (from, to) in words {
        assert_eq!(from.len(), to.len());
        if let Some(at) = edit.bytes.windows(from.len()).position(|window| window == from.as_bytes()) {
            bytes[at..at + to.len()].copy_from_slice(to.as_bytes());
        }
    }
    (bytes != edit.bytes).then(|| TextChange::read(bytes).unwrap())
}

/// Makes `change` to the events of the store in `path`, and has all that follows from it follow: the ids, what
/// names them, the states and the rows. No row of a record that this does not touch is written. Gives the id that
/// each event has now.
fn change_events<F: Writing>(path: &Path, side: Side, change: impl FnOnce(&mut Events)) -> BTreeMap<Id, Id> {
    let before = read_store::<F>(path, side);
    let mut events = Events::of(&before);
    change(&mut events);
    let renamed = give_ids::<F>(&mut events.events);
    rewrite::<F>(path, &before, &events.store(), &renamed);
    renamed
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
    let mut places: BTreeMap<Id, RowPlaces> = BTreeMap::new();
    for (id, record) in before.records.iter().filter(|(id, _)| !is_the_same(id)) {
        places.insert(*renamed.get(id).unwrap_or(id), writer.remove_record(*id, record));
    }
    for id in after.records.keys().filter(|id| !is_the_same(id)) {
        writer.write_record(after, *id, places.get(id).unwrap_or(&RowPlaces::new()));
    }
}

fn holds_the_same(was: &Record, is: &Record) -> bool {
    match (&was.state, &is.state) {
        (Some(was), Some(is)) => {
            (&was.head, &was.values, &was.edit, &was.text_bytes) == (&is.head, &is.values, &is.edit, &is.text_bytes)
        }
        (was, is) => was.is_none() && is.is_none(),
    }
}
