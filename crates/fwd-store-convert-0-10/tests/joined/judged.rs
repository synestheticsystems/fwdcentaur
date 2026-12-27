//! What the converter makes, passed by the judge.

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
    // It writes beside itself what it was asked.
    fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/stand-ins/old-build.sh"), at("old-build")).unwrap();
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

/// The tables of `store` by their names, each with the statement that made it and its rows in the order that they
/// stand in.
fn tables(store: &Connection) -> BTreeMap<String, (String, Vec<Vec<Value>>)> {
    let mut made = store.prepare("SELECT name, sql FROM sqlite_master WHERE type = 'table'").unwrap();
    let made = made.query_map([], |row| Ok((row.get(0)?, row.get(1)?))).unwrap();
    let rows = |table: &str| {
        let mut every = store.prepare(&format!(r#"SELECT "rowid", * FROM "{table}" ORDER BY "rowid""#)).unwrap();
        let columns = every.column_count();
        let rows = every.query_map([], |row| (0..columns).map(|column| row.get(column)).collect()).unwrap();
        rows.map(Result::unwrap).collect()
    };
    made.map(Result::unwrap).map(|(name, sql): (String, String)| (name.clone(), (sql, rows(&name)))).collect()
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
    let [made, kept] =
        [&new, &fixture("converted")].map(|folder| tables(&open_immutable(&folder.join(store)).unwrap()));
    assert_eq!(made.keys().collect::<Vec<_>>(), kept.keys().collect::<Vec<_>>());
    assert_eq!((made["_ankurah_entity"].1.len(), made["_ankurah_event"].1.len()), (709, 915));
    for (table, rows) in &made {
        assert!(*rows == kept[table], "the table {table}");
    }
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
