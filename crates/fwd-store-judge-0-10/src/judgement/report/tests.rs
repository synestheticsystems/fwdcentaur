use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use super::{ReportError, ReportFolder, VERDICT};
use crate::findings::{Findings, Side};
use crate::folder::{DataFolder, NEW_STORE};
use crate::judgement::{census, Judgement};
use crate::test_stores::carried::{carried, fixture_folder, judged, partner, record, OLD, TABLE};

/// The judgement on the fixture's store and the one it was carried over to in memory.
fn good() -> Judgement {
    let new = carried(&OLD).store();
    let (findings, counts, comparison) = judged(&OLD, &new);
    let census = census::take(&OLD, &new, &comparison.pairing, &mut Findings::default());
    Judgement { findings, counts, comparison: Some(comparison), census: Some(census) }
}

/// A folder with a store in it, to be judged beside the fixture's, and the path of that store.
fn new_folder(scratch: &Path) -> (PathBuf, PathBuf) {
    let folder = scratch.join("new");
    fs::create_dir(&folder).unwrap();
    let store = folder.join(NEW_STORE);
    fs::write(&store, "abc").unwrap();
    (folder, store)
}

/// Writes the report on `judgement` into a folder, with a file in the place of the new store.
fn write(judgement: &Judgement, scratch: &Path) -> PathBuf {
    let (new, _) = new_folder(scratch);
    let (old, report) = (fixture_folder("migrated"), scratch.join("report"));
    let folder = ReportFolder::make(&report, [&old, &new]).unwrap();
    write_into(&folder, judgement, [&old, &new]).unwrap();
    report
}

fn write_into(folder: &ReportFolder, judgement: &Judgement, [old, new]: [&Path; 2]) -> Result<(), ReportError> {
    let folders = (&DataFolder::read(old, Side::Old).unwrap(), &DataFolder::read(new, Side::New).unwrap());
    folder.write(judgement, folders, &TABLE)
}

/// The lines of a file of columns, without its heading.
fn rows(report: &Path, name: &str, heading: &str) -> Vec<String> {
    let text = fs::read_to_string(report.join(name)).unwrap();
    assert!(text.ends_with('\n') && !text.contains('\r'));
    let mut lines = text.lines().map(str::to_owned);
    assert_eq!(lines.next().as_deref(), Some(heading));
    let lines: Vec<String> = lines.collect();
    assert!(lines.is_sorted(), "{name}");
    lines
}

#[test]
fn the_verdict_says_whether_the_folder_passed_and_of_which_stores() {
    let mut judgement = good();
    let said = |judgement: &Judgement| {
        let scratch = tempfile::tempdir().unwrap();
        fs::read_to_string(write(judgement, scratch.path()).join(VERDICT)).unwrap()
    };
    let verdict: serde_json::Value = serde_json::from_str(&said(&judgement)).unwrap();
    let expected = serde_json::json!({
        "passed": true,
        "old_store_sha256": "82ddff776e872875039e76f7af97354a7555e94f81166a7e8ad552d19c066775",
        "new_store_sha256": "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
    });
    assert_eq!(verdict, expected);
    judgement.comparison = None;
    assert!(said(&judgement).contains("\"passed\":false"), "a judgement that compared nothing");
}

#[test]
fn the_maps_name_every_pair_and_the_records_not_carried_have_their_reason() {
    let scratch = tempfile::tempdir().unwrap();
    let report = write(&good(), scratch.path());
    let records = rows(&report, "record-map.tsv", "old record\tnew record");
    let task = record("Sweep the pier");
    assert_eq!(records.len(), 462);
    assert!(records.contains(&format!("{task}\t{}", partner(task))));

    let events = rows(&report, "event-map.tsv", "old event\tnew event\tgeneration\told record\tnew record");
    assert_eq!(events.len(), 659);
    let board = record("Draw and hang the north pier's board");
    let last = OLD.events_of(&OLD.records[&board]).last().unwrap();
    let line = [last.id, partner(last.id)].map(|id| id.to_string()).join("\t");
    let line = format!("{line}\t{}\t{board}\t{}", last.generation(), partner(board));
    assert!(last.generation() > 1 && events.contains(&line), "{line}");

    let not_carried = rows(&report, "not-carried.tsv", "old record\treason\tnew id");
    assert_eq!(not_carried.len(), 267);
    let reasons: BTreeSet<&str> = not_carried.iter().map(|line| line.split('\t').nth(1).unwrap()).collect();
    let five = ["system root", "minted definition", "minted kind of edge", "moved definition", "undone session record"];
    assert_eq!(reasons, five.into());
    // The table gives a minted definition an id, and has none for one of fwd's own that moved.
    let quotation = TABLE.component("text.quotation").unwrap();
    let line = format!("{}\tminted definition\t{}", quotation.old_id, quotation.new_id.unwrap());
    assert!(not_carried.contains(&line), "{line}");
    let title = crate::test_stores::carried::own_property(&OLD, "task", "title");
    assert!(not_carried.contains(&format!("{title}\tmoved definition\t")));
}

#[test]
fn the_counts_that_both_programs_make_have_a_line_each_and_one_for_a_kind_that_a_project_has_none_of() {
    let scratch = tempfile::tempdir().unwrap();
    let counts = rows(&write(&good(), scratch.path()), "counts.tsv", "count\tkind\tproject\tnumber");
    // Thirteen kinds in two projects, five over both, and six accounts of records and of events.
    assert_eq!(counts.len(), 26 + 5 + 12);
    for line in [
        "new records\tdecision\tb24e7d08-95a1-4f36-9c60-7e18d3a2f54b\t0",
        "new records\tmessage\t6f1c2a90-3b5d-4c7e-8a21-0d9e4b7c5f13\t35",
        "new records over the node\tmessage\t\t41",
        "old events\tundone session record\t\t3",
        "old records\tcarried\t\t462",
    ] {
        assert!(counts.iter().any(|count| count == line), "{line}");
    }
}

/// Two empty folders to be judged, under `scratch`.
fn judged_folders(scratch: &Path) -> [PathBuf; 2] {
    ["old", "new"].map(|name| {
        let folder = scratch.join(name);
        fs::create_dir(&folder).unwrap();
        folder
    })
}

fn is_empty(folder: &Path) -> bool {
    fs::read_dir(folder).unwrap().next().is_none()
}

#[test]
fn a_report_in_a_folder_that_is_judged_is_refused_and_nothing_is_made_there() {
    let scratch = tempfile::tempdir().unwrap();
    let [old, new] = judged_folders(scratch.path());
    let link = scratch.path().join("a link to the new folder");
    std::os::unix::fs::symlink(&new, &link).unwrap();
    for (report, judged) in
        [(old.clone(), &old), (old.join("report"), &old), (new.join("report"), &new), (link.join("report"), &new)]
    {
        let refused = ReportFolder::make(&report, [&old, &new]);
        assert!(matches!(refused, Err(ReportError::InAJudgedFolder(found)) if found == *judged), "{report:?}");
    }
    assert!(is_empty(&old) && is_empty(&new));
}

/// Made on the way, the missing folder would give the path another meaning than it had when it was looked at.
#[test]
fn a_report_under_a_folder_that_is_not_there_is_refused_and_nothing_is_made() {
    let scratch = tempfile::tempdir().unwrap();
    let [old, new] = judged_folders(scratch.path());
    let missing = scratch.path().join("missing");
    for report in [missing.join("../new/report"), missing.join("report")] {
        let refused = ReportFolder::make(&report, [&old, &new]);
        assert!(matches!(refused, Err(ReportError::File { .. })), "{report:?}");
    }
    assert!(!missing.exists() && is_empty(&new));
}

/// A link that leads nowhere is there too: asked for with a slash behind it, a folder would be made where it leads.
#[test]
fn a_report_folder_that_is_there_is_refused_by_whatever_name_and_nothing_is_made() {
    let scratch = tempfile::tempdir().unwrap();
    let [old, new] = judged_folders(scratch.path());
    let [there, link, nowhere] = ["there", "link", "nowhere"].map(|name| scratch.path().join(name));
    fs::create_dir(&there).unwrap();
    std::os::unix::fs::symlink(&nowhere, &link).unwrap();
    for report in [there.join(""), there.join(".."), link.join(""), "/".into()] {
        let refused = ReportFolder::make(&report, [&old, &new]);
        assert!(matches!(refused, Err(ReportError::AlreadyThere(found)) if found == report), "{report:?}");
    }
    assert!(!nowhere.exists() && is_empty(&there));
}

#[test]
fn a_file_that_came_into_the_report_s_folder_is_not_written_over_though_it_is_a_judged_store() {
    for name in ["report.txt", VERDICT] {
        let scratch = tempfile::tempdir().unwrap();
        let ((new, store), old) = (new_folder(scratch.path()), fixture_folder("migrated"));
        let report = scratch.path().join("report");
        let folder = ReportFolder::make(&report, [&old, &new]).unwrap();
        fs::hard_link(&store, report.join(name)).unwrap();
        let written = write_into(&folder, &good(), [&old, &new]);
        assert_eq!(fs::read_to_string(&store).unwrap(), "abc", "the judged store, by {name}");
        assert!(matches!(written, Err(ReportError::File { path, .. }) if path.ends_with(name)), "{name}");
    }
}

#[test]
fn a_report_stands_where_its_folder_was_made_though_a_link_on_the_way_leads_elsewhere_since() {
    let scratch = tempfile::tempdir().unwrap();
    let ((new, _), old) = (new_folder(scratch.path()), fixture_folder("migrated"));
    let [first, second, way] = ["first", "second", "way"].map(|name| scratch.path().join(name));
    fs::create_dir(&first).unwrap();
    fs::create_dir_all(second.join("report")).unwrap();
    std::os::unix::fs::symlink(&first, &way).unwrap();
    let folder = ReportFolder::make(&way.join("report"), [&old, &new]).unwrap();
    fs::remove_file(&way).unwrap();
    std::os::unix::fs::symlink(&second, &way).unwrap();
    write_into(&folder, &good(), [&old, &new]).unwrap();
    assert!(is_empty(&second.join("report")), "the report went where the link leads now");
    assert!(first.join("report").join(VERDICT).exists());
}
