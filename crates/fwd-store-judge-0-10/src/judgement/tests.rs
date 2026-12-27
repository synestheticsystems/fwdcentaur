use std::path::Path;

use rusqlite::Connection;

use super::{judge, Judgement};
use crate::findings::{Check, Side};
use crate::folder::{DataFolder, FolderError, NEW_STORE};
use crate::store::{Component, FileError, Operation, Property, Value};
use crate::test_stores::carried::{carried, fixture_folder, judged as judged_in_memory, OLD, TABLE};
use crate::test_stores::pair_of_folders::{run_sql, PairOfFolders};
use crate::test_stores::small_store::{without_its_key, Things};

mod kept_pair;

#[test]
fn every_check_of_the_store_and_of_the_files_that_does_not_hold_is_named_and_not_the_first_alone() {
    // A folder with a store that nothing of the fixture's was carried into, a table too many, and no other file.
    let scratch = tempfile::tempdir().unwrap();
    let store = Things::new().write(scratch.path());
    Connection::open(&store).unwrap().execute(r#"CREATE TABLE "stray" ("id")"#, []).unwrap();
    std::fs::rename(store, scratch.path().join(NEW_STORE)).unwrap();
    let old = DataFolder::read(&fixture_folder("migrated"), Side::Old).unwrap();
    let new = DataFolder::read(scratch.path(), Side::New).unwrap();
    let judgement = judge(&old, &new, &TABLE).unwrap();
    assert!(!judgement.passes());
    let report = judgement.to_string();
    for (check, places) in [
        (Check::TableOfNoComponent, 1),
        (Check::SignpostMissing, 1),
        (Check::FileMissing, 6),
        (Check::OldRecordWithoutPartner, 462),
        (Check::NewRecordWithoutPartner, 9),
        (Check::TimestampsDiffer, 0),
    ] {
        assert!(report.contains(&format!("  {places}\t{}\n", check.says())), "{report}");
    }
    assert!(report.contains("  -\t-\tstray\t"), "{report}");
    let missing = format!("\t-\t-\t{}", Check::OldRecordWithoutPartner.says());
    assert_eq!(report.lines().filter(|line| line.ends_with(&missing)).count(), 462, "each place has a line");
}

#[test]
fn a_report_on_values_that_differ_says_none_of_them() {
    // The new store with a letter more in every text that a record of fwd's was given.
    let mut new = carried(&OLD);
    let texts = new.events.iter_mut().flat_map(|event| &mut event.operations).filter_map(|operation| match operation {
        Operation::Changes(changes) => Some(changes.iter_mut().flatten()),
        _ => None,
    });
    for (property, value) in texts.flatten() {
        if let (Property::Defined(_), Some(Value::Text(text))) = (property, value) {
            text.push('.');
        }
    }
    let (findings, counts, comparison) = judged_in_memory(&OLD, &new.store());
    let differ = findings.iter().filter(|finding| finding.check == Check::ValueDiffers).count();
    let report = Judgement { findings, counts, comparison: Some(comparison), census: None }.to_string();
    let mut said = 0;
    for record in OLD.records.values().filter(|record| matches!(record.components.first(), Some(Component::Defined(_))))
    {
        let state = record.state.as_ref().unwrap();
        let values = state.values.values().filter_map(|written| written.value.as_ref()?.as_text());
        for text in values.chain(state.texts.values().map(String::as_str)).filter(|text| text.contains(' ')) {
            said += 1;
            assert!(!report.contains(text), "the report says {text:?}");
        }
    }
    assert!(differ > 500 && said > 100, "{differ} {said}");
}

#[test]
fn nothing_is_compared_with_an_old_store_that_does_not_hold_together() {
    let pair = PairOfFolders::copied();
    // One attestation of one byte, on the first event that was stored.
    let attested =
        r#"UPDATE "_ankurah_event" SET "attestations" = x'01000000000000000100000000000000AA' WHERE "rowid" = 1"#;
    run_sql(&pair.old_store(), attested);
    let judgement = pair.judged();
    assert!(!judgement.passes() && judgement.comparison.is_none() && judgement.census.is_none());
    let checks: Vec<Check> = judgement.findings.iter().map(|finding| finding.check).collect();
    assert_eq!(checks, [Check::Attested]);
    assert!(judgement.to_string().ends_with("so nothing was compared\n"));
}

#[test]
fn a_state_that_stands_twice_is_a_fault_of_the_old_store_too() {
    let pair = PairOfFolders::copied();
    let again = r#"INSERT INTO "_ankurah_entity" SELECT * FROM "_ankurah_entity" WHERE "rowid" = 1"#;
    run_sql(&pair.old_store(), &format!("{} {again}", without_its_key("_ankurah_entity")));
    assert_eq!(pair.faults(), [Check::RecordedTwice].into());
}

#[test]
fn a_table_that_the_old_engine_does_not_have_is_a_fault_of_the_old_store() {
    for (table, sql) in [
        ("stray", r#"CREATE TABLE "stray" ("id" TEXT)"#),
        // The ordered maps, which the new engine alone keeps.
        ("_ankurah_map", r#"CREATE TABLE "_ankurah_map" ("map" TEXT); INSERT INTO "_ankurah_map" VALUES ('m')"#),
    ] {
        let pair = PairOfFolders::copied();
        run_sql(&pair.old_store(), sql);
        let judgement = pair.judged();
        let found: Vec<_> = judgement.findings.iter().map(|found| (found.check, found.name.as_deref())).collect();
        assert_eq!(found, [(Check::TableOfNoComponent, Some(table))]);
    }
}

#[test]
fn there_is_no_judgement_on_a_folder_that_did_not_stay_as_it_was() {
    let write = |store: &Path| run_sql(store, r#"INSERT INTO "_ankurah_meta" VALUES ('more', 'x')"#);
    let old_written = refused_after(|pair| write(&pair.old_store()));
    assert!(matches!(old_written, FolderError::Written(store) if store.ends_with("old/store.sqlite")));
    let new_written = refused_after(|pair| write(&pair.new_store()));
    assert!(matches!(new_written, FolderError::Written(store) if store.ends_with("new/store-0.10.sqlite")));
    // Beside a file that the judge does not open, where nothing but the second look at the folder finds it.
    let not_closed = refused_after(|pair| std::fs::write(pair.new.join("store.sqlite-wal"), "").unwrap());
    let FolderError::Store(FileError::NotClosed(found)) = not_closed else { panic!("{not_closed:?}") };
    assert!(found.ends_with("new/store.sqlite-wal"));
    // An old folder may have this one, but it may not come between the two looks.
    let log = "projects/6f1c2a90-3b5d-4c7e-8a21-0d9e4b7c5f13/anchors.sqlite-wal";
    let written_to = refused_after(|pair| std::fs::write(pair.old.join(log), "").unwrap());
    let FolderError::CameOrWent(found) = written_to else { panic!("{written_to:?}") };
    assert!(found.ends_with(log));
}

/// Why the two folders are not judged where `change` is made to them after they were read.
fn refused_after(change: impl FnOnce(&PairOfFolders)) -> FolderError {
    let pair = PairOfFolders::copied();
    let (old, new) = pair.read();
    change(&pair);
    match judge(&old, &new, &TABLE) {
        Err(error) => error,
        Ok(judgement) => panic!("{}", judgement.verdict()),
    }
}
