use rusqlite::Connection;

use super::{judge, Judgement};
use crate::findings::Check;
use crate::folder::{DataFolder, NEW_STORE};
use crate::store::{Component, Operation, Property, Value};
use crate::test_stores::carried::{carried, fixture_folder, judged as judged_in_memory, OLD, TABLE};
use crate::test_stores::pair_of_folders::{run_sql, PairOfFolders};
use crate::test_stores::small_store::Things;

mod kept_pair;

#[test]
fn every_check_of_the_store_and_of_the_files_that_does_not_hold_is_named_and_not_the_first_alone() {
    // A folder with a store that nothing of the fixture's was carried into, a table too many, and no other file.
    let scratch = tempfile::tempdir().unwrap();
    let store = Things::new().write(scratch.path());
    Connection::open(&store).unwrap().execute(r#"CREATE TABLE "stray" ("id")"#, []).unwrap();
    std::fs::rename(store, scratch.path().join(NEW_STORE)).unwrap();
    let old = DataFolder::read(&fixture_folder("migrated")).unwrap();
    let new = DataFolder::read(scratch.path()).unwrap();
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
