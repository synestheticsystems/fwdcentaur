//! The data folders in `crates/fixtures/store-c8df01cc`, whose README says what each holds.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use tempfile::TempDir;

use crate::carry::c8df01cc::shapes::Id32;
use crate::carry::c8df01cc::store::OldStore;
use crate::carry::c8df01cc::survey::{Survey, SurveyError};
use crate::files::sha256_of;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/store-c8df01cc")
}

/// What the README says of the folder `name`.
pub fn readme_of(name: &str) -> String {
    let readme = fs::read_to_string(root().join("README.md")).unwrap();
    let (_, section) = readme.split_once(&format!("\n### `{name}`\n")).expect("a section for the folder");
    section.split("\n### ").next().unwrap().to_owned()
}

/// A hold that stands, as the README tells of it, with what the comment of it is to say.
pub struct ToldHold {
    pub task: Id32,
    pub status: String,
    pub author: Id32,
    pub time: u64,
    pub reason: String,
}

pub fn holds_told_of(name: &str) -> Vec<ToldHold> {
    let readme = readme_of(name);
    let rows = readme.lines().map(|line| line.split(" | ").collect::<Vec<_>>());
    let id = |column: &str| Id32::from_base64(column.trim_matches('`')).unwrap();
    let hold = |columns: Vec<&str>| {
        let [_, task, _, status, author, author_id, time, reason] = columns[..] else { return None };
        (author.ends_with(", its maker") || author.ends_with(", its assignee")).then(|| ToldHold {
            task: id(task),
            status: status.to_owned(),
            author: id(author_id),
            time: time.parse().unwrap(),
            reason: serde_json::from_str(reason.trim_end_matches(" |").trim_matches('`')).unwrap(),
        })
    };
    rows.filter_map(hold).collect()
}

/// A hold that is over, as the README tells of it, whose reason no comment is to say.
pub struct ToldFormerHold {
    pub task: Id32,
    /// Whether the task was given another reason while it was on hold. Where it was not, the hold ended.
    pub replaced: bool,
    pub reason: String,
}

pub fn former_holds_told_of(name: &str) -> Vec<ToldFormerHold> {
    let readme = readme_of(name);
    let rows = readme.lines().map(|line| line.split(" | ").collect::<Vec<_>>());
    let hold = |columns: Vec<&str>| {
        let [_, task, was @ ("ended" | "replaced"), reason] = columns[..] else { return None };
        Some(ToldFormerHold {
            task: Id32::from_base64(task.trim_matches('`')).unwrap(),
            replaced: was == "replaced",
            reason: serde_json::from_str(reason.trim_end_matches(" |").trim_matches('`')).unwrap(),
        })
    };
    rows.filter_map(hold).collect()
}

/// The scope to which the checkout of the project harbor is bound in `migrated`.
pub fn scope_with_a_checkout() -> Id32 {
    Id32::from_base64("zXcOCi1zudz5seMWQejnihD4EUVYJJtBtlW-1HnD7mo").unwrap()
}

/// The greatest time of the store, as the README tells of it.
pub fn latest_time_told_of(name: &str) -> u64 {
    let readme = readme_of(name);
    let (_, told) = readme.split_once("- The greatest timestamp of the store is ").unwrap();
    told.split(',').next().unwrap().parse().unwrap()
}

pub fn store(name: &str) -> OldStore {
    OldStore::open(&root().join(name).join("store.sqlite")).unwrap()
}

pub fn survey(name: &str) -> Survey {
    Survey::read(&store(name)).unwrap()
}

/// A copy of the folder `name`, at `data` in a folder of its own.
pub fn copy(name: &str) -> (TempDir, PathBuf) {
    let scratch = TempDir::new().unwrap();
    let data = scratch.path().join("data");
    copy_folder(&root().join(name), &data);
    (scratch, data)
}

fn copy_folder(from: &Path, to: &Path) {
    fs::create_dir(to).unwrap();
    for entry in fs::read_dir(from).unwrap().map(Result::unwrap) {
        let to = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_folder(&entry.path(), &to);
        } else {
            fs::copy(entry.path(), to).unwrap();
        }
    }
}

/// The store of `migrated` as it reads once `alter` has changed rows of it by plain SQLite.
pub fn altered(alter: impl FnOnce(&Connection)) -> Result<Survey, SurveyError> {
    let (_scratch, data) = copy("migrated");
    let store = data.join("store.sqlite");
    alter_store(&store, alter);
    Survey::read(&OldStore::open(&store)?)
}

pub fn alter_store(store: &Path, alter: impl FnOnce(&Connection)) {
    let db = Connection::open(store).unwrap();
    // The first leaves no write-ahead log behind. The index calls a function of Ankurah's engine, which
    // plain SQLite does not have, at every write to the table.
    db.execute_batch(r#"PRAGMA journal_mode = DELETE; DROP INDEX "_ankurah_entity_id_bytes_idx";"#).unwrap();
    alter(&db);
}

/// Gives the first two rows of `table` each other's place, and their ids as they stood before.
pub fn first_two_rows_swapped(db: &Connection, table: &str) -> [String; 2] {
    let mut rows = db.prepare(&format!(r#"SELECT "rowid", "id" FROM "{table}" ORDER BY "rowid" LIMIT 2"#)).unwrap();
    let rows = rows.query_map([], |row| Ok((row.get(0)?, row.get(1)?))).unwrap();
    let rows: Vec<(i64, String)> = rows.map(Result::unwrap).collect();
    let [(first, first_id), (second, second_id)] = rows.try_into().unwrap();
    for (row, id) in [(-1, &first_id), (first, &second_id), (second, &first_id)] {
        db.execute(&format!(r#"UPDATE "{table}" SET "rowid" = ? WHERE "id" = ?"#), rusqlite::params![row, id]).unwrap();
    }
    [first_id, second_id]
}

/// Every file under `folder`, with its bytes, and every folder, with none.
pub fn everything_in(folder: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    let mut found = BTreeMap::new();
    for path in fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().path()) {
        if path.is_dir() {
            found.extend(everything_in(&path));
            found.insert(path, None);
        } else {
            let bytes = fs::read(&path).unwrap();
            found.insert(path, Some(bytes));
        }
    }
    found
}

/// [`everything_in`] a folder, by the paths from there.
pub fn everything_inside(folder: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    let everything = everything_in(folder).into_iter();
    everything.map(|(path, bytes)| (path.strip_prefix(folder).unwrap().to_owned(), bytes)).collect()
}

/// What builds and tests go by is these bytes, so a file that is altered, left out or added is told of here first.
#[test]
fn the_list_of_the_files_names_every_file_of_the_folders_with_its_size_and_checksum() {
    let folders = fs::read_dir(root()).unwrap().map(|entry| entry.unwrap().path());
    let folders = folders.filter(|path| path.is_dir() && !path.ends_with("recipe"));
    let everything = folders.flat_map(|folder| everything_in(&folder));
    let files = everything.filter_map(|(path, bytes)| Some((path, bytes?.len())));
    let row = |(path, size): (PathBuf, usize)| {
        let name = path.strip_prefix(root()).unwrap().display().to_string();
        format!("{name}\t{size}\t{}", sha256_of(&path).unwrap())
    };
    let there: BTreeSet<String> = files.map(row).collect();
    let list = fs::read_to_string(root().join("FILES.tsv")).unwrap();
    let listed = list.strip_prefix("file\tbytes\tsha256\n").expect("the header");
    assert_eq!(listed.lines().map(str::to_owned).collect::<BTreeSet<_>>(), there);
}
