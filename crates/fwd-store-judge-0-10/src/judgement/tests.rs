use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use rusqlite::Connection;

use super::{judge_folders, judge_stores, Judgement};
use crate::carried::{carried, fixture_folder, judged as judged_in_memory, OLD, TABLE};
use crate::findings::Check;
use crate::folder::{DataFolder, NEW_STORE, OLD_STORE};
use crate::published_file::Things;
use crate::store::{Component, Operation, Property, StoreFile, Value};

mod kept_pair;

fn fixture() -> PathBuf {
    fixture_folder("migrated").join(OLD_STORE)
}

fn judged(old: &Path, new: &Path) -> Judgement {
    judge_stores(&StoreFile::open(old).unwrap(), &StoreFile::open(new).unwrap(), &TABLE).unwrap()
}

/// The fixture's store beside one that nothing of it was carried into, which has a fault of its own.
fn judged_beside_a_stranger(folder: &Path) -> Judgement {
    let new = Things::new().write(folder);
    Connection::open(&new).unwrap().execute(r#"CREATE TABLE "stray" ("id")"#, []).unwrap();
    judged(&fixture(), &new)
}

#[test]
fn every_check_that_does_not_hold_is_named_and_not_the_first_alone() {
    let folder = tempfile::tempdir().unwrap();
    let judgement = judged_beside_a_stranger(folder.path());
    assert!(!judgement.passes());
    let report = judgement.to_string();
    for (check, places) in [
        (Check::TableOfNoComponent, 1),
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
fn two_runs_on_one_pair_write_the_same_report_and_leave_both_folders_as_they_were() {
    let listing = |folder: &Path| -> BTreeMap<PathBuf, Vec<u8>> {
        let files = std::fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().path()).filter(|path| path.is_file());
        files.map(|path| (path.clone(), std::fs::read(path).unwrap())).collect()
    };
    let folder = tempfile::tempdir().unwrap();
    let new = Things::new().write(folder.path());
    let old = fixture();
    let before = (listing(old.parent().unwrap()), listing(folder.path()));
    let report = judged(&old, &new).to_string();
    assert_eq!(judged(&old, &new).to_string(), report);
    assert_eq!((listing(old.parent().unwrap()), listing(folder.path())), before);
}

#[test]
fn nothing_is_compared_with_an_old_store_that_does_not_hold_together() {
    let folder = tempfile::tempdir().unwrap();
    let old = folder.path().join("old.sqlite");
    std::fs::copy(fixture(), &old).unwrap();
    let file = Connection::open(&old).unwrap();
    // One attestation of one byte, on the first event that was stored.
    let attested =
        r#"UPDATE "_ankurah_event" SET "attestations" = x'01000000000000000100000000000000AA' WHERE "rowid" = 1"#;
    assert_eq!(file.execute(attested, []).unwrap(), 1);
    drop(file);
    let judgement = judged(&old, &Things::new().write(folder.path()));
    assert!(!judgement.passes() && judgement.comparison.is_none());
    let checks: Vec<Check> = judgement.findings.iter().map(|finding| finding.check).collect();
    assert_eq!(checks, [Check::Attested]);
    assert!(judgement.to_string().ends_with("so nothing was compared\n"));
}

#[test]
fn a_folder_is_judged_by_its_store_and_by_its_files_and_both_are_named() {
    let scratch = tempfile::tempdir().unwrap();
    let stranger = Things::new().write(scratch.path());
    let new = scratch.path().join("new");
    std::fs::create_dir(&new).unwrap();
    std::fs::rename(stranger, new.join(NEW_STORE)).unwrap();
    let read = |path: &Path| DataFolder::read(path).unwrap();
    let judge = || judge_folders(&read(&fixture_folder("migrated")), &read(&new), &TABLE).unwrap();
    let judgement = judge();
    let failed = judgement.failed_checks();
    for check in [Check::SignpostMissing, Check::FileMissing, Check::OldRecordWithoutPartner, Check::MarkNotDefined] {
        assert_eq!(failed.contains_key(&check), check != Check::MarkNotDefined, "{check:?}");
    }
    assert!(!judgement.passes());
    assert_eq!(judge().to_string(), judgement.to_string());
}
