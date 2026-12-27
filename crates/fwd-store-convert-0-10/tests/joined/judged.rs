//! What the converter makes, passed by the judge.

use std::os::unix::fs::symlink;

use fwd_store_convert_0_10::files::sqlite::open_immutable;
use rusqlite::types::Value;
use rusqlite::Connection;
use tempfile::TempDir;

use super::*;

/// Runs the converter on the fixture's folder `name`, with the judge and with a stand-in for the build of fwd that
/// wrote it, and gives the folder in which `new` and `report` are now. The fixture is as it was.
fn converted(name: &str) -> TempDir {
    let scratch = TempDir::new().unwrap();
    let at = |name: &str| scratch.path().join(name);
    // In a folder of its own, since it writes beside itself what it was asked.
    symlink(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/stand-ins/old-build.sh"), at("old-build")).unwrap();
    let before = listing(&fixture(name));
    let mut converter = Command::new(env!("CARGO_BIN_EXE_fwd-store-convert-0-10"));
    converter.arg("--from").arg(fixture(name)).arg("--to").arg(at("new")).arg("--report").arg(at("report"));
    converter.arg("--old-fwd").arg(at("old-build")).arg("--judge").arg(program("fwd-store-judge-0-10"));
    let run = converter.output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert!(listing(&fixture(name)) == before, "the former folder is not as it was, or a file stands beside it");
    let told = |file: &str| fs::read_to_string(at("report/judge").join(file)).unwrap();
    assert!(told("verdict.json").contains(r#""passed":true"#));
    assert!(told("report.txt").starts_with("The new folder passes\n"));
    scratch
}

/// A table or an index of a store, as SQLite lists it.
#[derive(Debug, PartialEq)]
struct SchemaEntry {
    kind: String,
    name: String,
    of_table: String,
    /// The statement that made it, and none for an index that SQLite makes by itself.
    made_by: Option<String>,
}

fn schema(store: &Connection) -> Vec<SchemaEntry> {
    let mut listed = store.prepare("SELECT type, name, tbl_name, sql FROM sqlite_master ORDER BY type, name").unwrap();
    let listed = listed.query_map([], |row| {
        Ok(SchemaEntry { kind: row.get(0)?, name: row.get(1)?, of_table: row.get(2)?, made_by: row.get(3)? })
    });
    listed.unwrap().map(Result::unwrap).collect()
}

/// The rows of `table` in the order that they stand in, each with its place.
fn rows(store: &Connection, table: &str) -> Vec<Vec<Value>> {
    let mut rows = store.prepare(&format!(r#"SELECT "rowid", * FROM "{table}" ORDER BY "rowid""#)).unwrap();
    let columns = rows.column_count();
    let rows = rows.query_map([], |row| (0..columns).map(|column| row.get(column)).collect()).unwrap();
    rows.map(Result::unwrap).collect()
}

/// The judge's own tests are on the folder that is kept, and so is what else reads a converted folder.
#[test]
fn a_run_passed_by_the_judge_makes_the_folder_that_is_kept_beside_the_one_it_was_made_of() {
    let scratch = converted("migrated");
    let new = scratch.path().join("new");
    let (mut made, mut kept) = (listing(&new), listing(&fixture("converted")));
    // SQLite counts its writes in the file, so the store is held by what is in it.
    let store = Path::new("store-0.10.sqlite");
    assert!(made.remove(store).is_some() && kept.remove(store).is_some());
    assert!(made == kept, "{:?} and {:?}", made.keys(), kept.keys());
    let [made, kept] = [&new, &fixture("converted")].map(|folder| open_immutable(&folder.join(store)).unwrap());
    let listed = schema(&made);
    assert_eq!(listed, schema(&kept));
    for table in listed.iter().filter(|listed| listed.kind == "table") {
        assert!(rows(&made, &table.name) == rows(&kept, &table.name), "the table {}", table.name);
    }
    assert_eq!(["_ankurah_entity", "_ankurah_event"].map(|table| rows(&made, table).len()), [709, 915]);
}

/// No build marked anything in this folder, so that the conversion makes the definition of the mark itself.
#[test]
fn the_judge_passes_a_folder_without_the_mark_and_counts_the_three_records_of_its_definition_among_what_was_added() {
    let scratch = converted("unmarked");
    let report = fs::read_to_string(scratch.path().join("report/judge/report.txt")).unwrap();
    for added in [
        "  3\tnew records without a partner: the definition of the mark",
        "  3\tnew records without a partner: comments of holds",
        "  2\tnew events without a partner in carried records: a task put on hold",
        "  29\tformer ids: added",
        "  362\tnew records",
    ] {
        assert!(report.lines().any(|line| line == added), "{added:?} is not in\n{report}");
    }
}
