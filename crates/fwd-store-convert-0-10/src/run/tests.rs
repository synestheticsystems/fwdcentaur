mod conversion;
mod new_store;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use ankurah::EntityId;
use tempfile::TempDir;

use super::*;
use crate::carry::new_store::{Difference, Differences};
use crate::fixture::{self, alter_store, copy, everything_in, everything_inside};
use crate::fwd::former::kinds::Kind;
use crate::report::{REFUSALS, TEXT};

/// A copy of the folder `name` with the path of a report beside it, which is not made yet.
fn copy_and_report(name: &str) -> (TempDir, PathBuf, PathBuf) {
    let (scratch, data) = copy(name);
    let report = scratch.path().join("report");
    (scratch, data, report)
}

/// The report of a run on the fixture `migrated`, by the names of its files.
fn report_of_the_fixture() -> BTreeMap<String, String> {
    let (_scratch, data, report) = copy_and_report("migrated");
    survey(&data, &report).unwrap_or_else(|error| panic!("{error}"));
    files_of(&report)
}

fn files_of(report: &Path) -> BTreeMap<String, String> {
    let entries = fs::read_dir(report).unwrap().map(Result::unwrap);
    let read =
        |entry: fs::DirEntry| (entry.file_name().into_string().unwrap(), fs::read_to_string(entry.path()).unwrap());
    entries.map(read).collect()
}

/// The lines of a table below its header, by their columns.
fn rows<'a>(table: &'a str, header: &str) -> Vec<Vec<&'a str>> {
    let body = table.strip_prefix(&format!("{header}\n")).unwrap_or_else(|| panic!("not the header: {table:.80}"));
    let lines: Vec<&str> = body.strip_suffix('\n').expect("a line feed after the last line").split('\n').collect();
    assert!(
        lines.windows(2).all(|two| two[0].as_bytes() < two[1].as_bytes()),
        "in the order of their bytes, each once"
    );
    lines.iter().map(|line| line.split('\t').collect()).collect()
}

#[test]
fn a_run_leaves_a_report_that_its_owner_alone_can_read_and_changes_nothing_else() {
    let (scratch, data, report) = copy_and_report("migrated");
    let before = everything_in(scratch.path());
    let text = survey(&data, &report).unwrap_or_else(|error| panic!("{error}"));
    let after = everything_in(scratch.path());
    let others: BTreeMap<_, _> = after.into_iter().filter(|(path, _)| !path.starts_with(&report)).collect();
    assert!(before == others, "the run changed what is there");
    assert_eq!(fs::metadata(&report).unwrap().permissions().mode() & 0o777, 0o700);
    let files = files_of(&report);
    let names: Vec<&str> = files.keys().map(String::as_str).collect();
    assert_eq!(names, ["counts.tsv", "event-map.tsv", "not-carried.tsv", "record-map.tsv", TEXT]);
    assert_eq!(files[TEXT], text, "what a person is told is what the report says");
}

#[test]
fn a_report_whose_folder_is_there_or_lies_in_the_data_folder_is_refused_and_the_folder_is_left() {
    let (_scratch, data, report) = copy_and_report("migrated");
    fs::create_dir(&report).unwrap();
    fs::write(report.join(TEXT), "of an earlier run").unwrap();
    assert!(matches!(survey(&data, &report), Err(RunError::Folder(FolderError::Exists(_)))));
    assert_eq!(files_of(&report), [(TEXT.to_owned(), "of an earlier run".to_owned())].into());
    assert!(matches!(survey(&data, &data.join("report")), Err(RunError::Folder(FolderError::Overlap { .. }))));
    assert!(!data.join("report").exists());
}

#[test]
fn the_same_folder_gives_the_same_report_every_time() {
    assert!(report_of_the_fixture() == report_of_the_fixture());
}

#[test]
fn every_old_record_is_in_the_map_or_in_the_list_of_those_not_carried_and_in_one_of_them() {
    let report = report_of_the_fixture();
    let map = rows(&report["record-map.tsv"], "old record\tnew record");
    let not_carried = rows(&report["not-carried.tsv"], "old record\treason\tnew id");
    let named: Vec<&str> = map.iter().chain(&not_carried).map(|columns| columns[0]).collect();
    let store = fixture::survey("migrated");
    let every: BTreeSet<String> = store.records.iter().map(|record| record.id.to_base64()).collect();
    assert_eq!((map.len(), not_carried.len(), named.len()), (462, 267, every.len()));
    assert_eq!(named.iter().map(|id| id.to_string()).collect::<BTreeSet<_>>(), every);
    let new: BTreeSet<&str> = map.iter().map(|columns| columns[1]).collect();
    assert_eq!(new.len(), map.len(), "two old records are one new one");

    let events = rows(&report["event-map.tsv"], "old event\tnew event\tgeneration\told record\tnew record");
    assert_eq!(events.len(), 659);
    let records: BTreeSet<(&str, &str)> = map.iter().map(|columns| (columns[0], columns[1])).collect();
    for columns in &events {
        let [old, new, generation, old_record, new_record] = columns[..] else { panic!("{columns:?}") };
        assert!(records.contains(&(old_record, new_record)), "{columns:?}");
        // A record's id is that of its creation event, on both sides, and that is the one of generation 1.
        assert_eq!((old == old_record, new == new_record), (generation == "1", generation == "1"), "{columns:?}");
    }
}

#[test]
fn a_record_that_is_not_carried_stands_with_its_reason_and_the_id_that_the_table_gives_for_it() {
    let report = report_of_the_fixture();
    let mut counts: BTreeMap<(&str, bool), usize> = BTreeMap::new();
    for columns in rows(&report["not-carried.tsv"], "old record\treason\tnew id") {
        *counts.entry((columns[1], columns[2].is_empty())).or_default() += 1;
    }
    let expected = [
        (("system root", true), 1),
        (("minted definition", false), 187),
        // Dropped by the Commons.
        (("minted definition", true), 22),
        (("minted kind of edge", false), 20),
        (("moved definition", true), 36),
        (("undone session record", true), 1),
    ];
    assert_eq!(counts, expected.into());
}

#[test]
fn the_counts_give_every_kind_in_every_project_and_add_up_to_the_store() {
    let report = report_of_the_fixture();
    let rows = rows(&report["counts.tsv"], "count\tkind\tproject\tnumber");
    let of = |count: &str| rows.iter().filter(|columns| columns[0] == count).collect::<Vec<_>>();
    let sum = |count| of(count).iter().map(|columns| columns[3].parse::<usize>().unwrap()).sum::<usize>();
    assert_eq!((sum("old records"), sum("old events")), (729, 928));
    assert_eq!((of("old records").len(), of("old events").len()), (6, 6));
    assert_eq!(of("new records").len(), 2 * Kind::ALL.len());
    // Carried are 171 that get a former id and 8 former ids; made are those 171 and 14 comments of holds.
    assert_eq!(sum("new records"), 171 + 8 + 171 + 14);
    let over_the_node: Vec<_> = of("new records over the node").iter().map(|columns| columns[1..].to_vec()).collect();
    let expected = [
        ["decision", "", "4"],
        ["message", "", "41"],
        ["principal", "", "12"],
        ["relation", "", "47"],
        ["task", "", "22"],
    ];
    assert_eq!(over_the_node, expected);
}

#[test]
fn the_text_tells_what_the_store_holds_and_what_becomes_of_it() {
    let text = &report_of_the_fixture()[TEXT];
    assert!(text.starts_with("729 records, 928 events\n"), "{text}");
    for (records, component, made) in [(22, "task", "made by a node"), (9, "cognition.intention", "minted")] {
        let line = |line: &str| {
            line.trim_start().starts_with(&format!("{records}  {component} (")) && line.ends_with(&format!(", {made}"))
        };
        assert!(text.lines().any(line), "{component} in {text}");
    }
    let roles = ["3  implementer", "1  lead", "2  reviewer", "1  triage", "2  supervisor, in earlier events alone"];
    let from = text.lines().skip_while(|line| !line.starts_with("  principal.agent_role ("));
    let given: Vec<&str> = from.skip(1).take_while(|line| line.starts_with("     ")).map(str::trim).collect();
    assert_eq!(given, roles, "{text}");
    for line in [
        "     462      659  carried",
        "     729      928  together",
        "      14  comments that say why a task is on hold",
        "time of what is made, in milliseconds: 1798146263270, the greatest that an old event bears; of a comment, that of its hold",
        "reasons that stand in such an entry alone: 2 of holds that ended, 1 that another replaced",
        "       2  edited",
        "      26  task",
        "       1  ties between writes that a later write settled",
        "       1  records whose last events are several",
        "  record F_aWk-jqLQNSiNmCIjRlneiyprwRZwxwtoGYAm7Z4oE, notification:",
        "       0  ties between writes that nothing settled, each kept as the old store has it",
        "       1        0  projects/6f1c2a90-3b5d-4c7e-8a21-0d9e4b7c5f13/checkouts.json",
        "       0        0  projects/b24e7d08-95a1-4f36-9c60-7e18d3a2f54b/checkouts.json",
    ] {
        assert!(text.contains(&format!("\n{line}\n")), "{line:?} in {text}");
    }
    let absent = text.lines().find(|line| line.contains("relation.to_id")).unwrap();
    assert!(
        absent.contains(", which a former id says QYgW6LTwde2RK0EfB9cqQm_dne8bVC8V9Bb74Un5CM0 had, now "),
        "{absent}"
    );
}

/// The report is handed on where the store is not.
#[test]
fn a_report_holds_nothing_of_what_a_record_says() {
    let report = report_of_the_fixture();
    for words in ["Sweep the pier", "Wait for", "mira", "otter", "tides.txt", "harbor", "Boards are of larch"] {
        for (name, file) in &report {
            assert!(!file.contains(words), "{name} holds {words:?}");
        }
    }
}

#[test]
fn a_store_that_is_refused_leaves_the_report_with_each_thing_it_is_refused_for_and_no_map() {
    let (_scratch, data, report) = copy_and_report("unmigrated");
    let Err(RunError::Refused(refusals)) = survey(&data, &report) else { panic!("not refused") };
    let files = files_of(&report);
    assert_eq!(files.keys().collect::<Vec<_>>(), [REFUSALS, TEXT]);
    assert!(files[TEXT].starts_with("713 records, 884 events\n"));
    assert_eq!(files[REFUSALS].lines().count(), refusals.0.len());
    assert_eq!(files[REFUSALS].matches("is of no kind that fwd writes\n").count(), 4);
}

#[test]
fn a_store_that_does_not_agree_with_itself_is_refused_with_every_fault_in_the_report() {
    let (_scratch, data, report) = copy_and_report("migrated");
    alter_store(&data.join("store.sqlite"), |db| {
        db.execute_batch(r#"DELETE FROM "_ankurah_entity" WHERE "rowid" IN (700, 701)"#).unwrap();
    });
    assert!(matches!(survey(&data, &report), Err(RunError::Store(SurveyError::Unsound(_)))));
    let files = files_of(&report);
    assert_eq!(files.keys().collect::<Vec<_>>(), [REFUSALS]);
    assert_eq!(files[REFUSALS].lines().filter(|line| line.ends_with("event(s) and no state")).count(), 2);
}

#[test]
fn a_new_store_that_differs_in_several_records_is_refused_with_each_of_them_in_the_report() {
    let scratch = TempDir::new().unwrap();
    let report = Report::begin(scratch.path().join("report")).unwrap();
    let differing = [(1, "yrs"), (2, "yrs"), (3, "lww")].map(|(nth, backend)| Difference::NotAsReplayed {
        record: EntityId::from_bytes([nth; 32]),
        backend: backend.into(),
    });
    let each = differing.each_ref().map(ToString::to_string);
    let refused = RunError::from(NewStoreError::NotAsWritten(Differences(differing.into()))).told_in(&report);
    assert!(refused.to_string().ends_with(&format!("{}, and 2 more such", each[0])), "{refused}");
    let told = fs::read_to_string(report.path(REFUSALS)).unwrap();
    assert_eq!(told.lines().collect::<Vec<_>>(), each);
}

#[test]
fn a_file_of_checkouts_that_names_what_is_not_there_is_told_of_and_one_with_no_rule_refuses_the_folder() {
    let checkouts = |data: &Path| data.join("projects/6f1c2a90-3b5d-4c7e-8a21-0d9e4b7c5f13/checkouts.json");
    let (_scratch, data, report) = copy_and_report("migrated");
    let nothing = "0123456789012345678901234567890123456789010";
    fs::write(checkouts(&data), format!("[{{\"scope\": \"{nothing}\"}}]")).unwrap();
    let text = survey(&data, &report).unwrap_or_else(|error| panic!("{error}"));
    let expected = "       0        1  projects/6f1c2a90-3b5d-4c7e-8a21-0d9e4b7c5f13/checkouts.json\n  0123";
    assert!(text.contains(expected), "{text}");

    let (_scratch, data, report) = copy_and_report("migrated");
    fs::write(checkouts(&data), "[{").unwrap();
    let refused = survey(&data, &report);
    let Err(RunError::Checkouts { path, error: CheckoutsError::NotJson(_) }) = &refused else { panic!("{refused:?}") };
    assert_eq!(*path, checkouts(&fs::canonicalize(&data).unwrap()));
    assert_eq!(files_of(&report)[REFUSALS], format!("{}\n", refused.unwrap_err()));
}

#[test]
fn a_record_that_two_tables_contradict_each_other_on_is_told_with_its_tables() {
    let (_scratch, data, report) = copy_and_report("migrated");
    let text = survey(&data, &report).unwrap_or_else(|error| panic!("{error}"));
    let line = "records placed by their last event, since the rows of two tables contradict each other: ";
    assert!(text.contains(&format!("\n{line}0\n")), "{text}");

    let (_scratch, data, report) = copy_and_report("migrated");
    let mut first = String::new();
    alter_store(&data.join("store.sqlite"), |db| [first, _] = fixture::first_two_rows_swapped(db, "quotation"));
    let text = survey(&data, &report).unwrap_or_else(|error| panic!("{error}"));
    let (_, told) = text.split_once(line).unwrap();
    let told: Vec<&str> = told.lines().take_while(|line| !line.is_empty()).collect();
    let ["1", record] = told[..] else { panic!("{told:?}") };
    let (tables, left) = record.split_once("; out of the order of ").unwrap();
    assert!(tables.starts_with(&format!("  record {first}, in the tables of placement (")), "{record}");
    assert!([", records.created (", ", text.quotation ("].iter().all(|table| tables.contains(table)), "{record}");
    assert!(left.starts_with("text.quotation (") && !left.contains(','), "{record}");
}
