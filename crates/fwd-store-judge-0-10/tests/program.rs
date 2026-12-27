//! What a program or a script that runs the judge goes by: its arguments, its last words, its status and its
//! report.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use rusqlite::Connection;

const JUDGE: &str = env!("CARGO_BIN_EXE_fwd-store-judge-0-10");

/// One of the fixture's data folders: `migrated`, or `converted`, which was made of it.
fn fixture(folder: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/store-c8df01cc").join(folder)
}

fn judged(old: &Path, new: &Path, report: &Path) -> Output {
    let definitions = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/definitions/definitions.tsv");
    let mut judge = Command::new(JUDGE);
    for (name, path) in [("--old", old), ("--new", new), ("--definitions", &*definitions), ("--report", report)] {
        judge.arg(name).arg(path);
    }
    judge.output().unwrap()
}

/// Every file of the folder, by its path from there, with what is in it.
fn listing(folder: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    for entry in std::fs::read_dir(folder).unwrap().map(Result::unwrap) {
        let (path, name) = (entry.path(), PathBuf::from(entry.file_name()));
        if path.is_dir() {
            files.extend(listing(&path).into_iter().map(|(below, bytes)| (name.join(below), bytes)));
        } else {
            files.insert(name, std::fs::read(path).unwrap());
        }
    }
    files
}

/// A copy in which everything has the permissions that it has in the fixture, since the judge compares them.
fn copy(folder: &str, to: &Path) {
    copy_folder(&fixture(folder), to);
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

#[test]
fn the_version_is_told_alone_and_with_no_other_argument() {
    let told = Command::new(JUDGE).arg("--version").output().unwrap();
    assert!(told.status.success());
    let version = concat!("fwd-store-judge-0-10 ", env!("CARGO_PKG_VERSION"), "\n");
    assert_eq!(String::from_utf8(told.stdout).unwrap(), version);
    assert_eq!(Command::new(JUDGE).args(["--version", "--old"]).output().unwrap().status.code(), Some(2));
}

#[test]
fn a_folder_that_passes_ends_with_0_and_two_runs_leave_both_as_they_were_and_write_one_report() {
    let scratch = tempfile::tempdir().unwrap();
    let (old, new, report) = (fixture("migrated"), fixture("converted"), scratch.path().join("report"));
    let before = (listing(&old), listing(&new));
    let run = judged(&old, &new, &report);
    let said = String::from_utf8(run.stdout).unwrap();
    assert_eq!(run.status.code(), Some(0), "{said}");
    assert!(said.ends_with("The new folder passes\n"), "{said}");
    let written = listing(&report);
    let second = scratch.path().join("second report");
    let run = judged(&old, &new, &second);
    assert_eq!(run.status.code(), Some(0), "{}", String::from_utf8_lossy(&run.stderr));
    assert!(listing(&second) == written, "two runs on one pair do not write one report");
    assert!((listing(&old), listing(&new)) == before, "a judged folder is not as it was, or a file stands beside it");

    let names: Vec<&str> = written.keys().map(|name| name.to_str().unwrap()).collect();
    let files = ["counts.tsv", "event-map.tsv", "not-carried.tsv", "record-map.tsv", "report.txt", "verdict.json"];
    assert_eq!(names, files);
    assert!(String::from_utf8_lossy(&written[Path::new("verdict.json")]).contains("\"passed\":true"));
    // Under its heading each file of columns has a line for each pair, for each record not carried, or for each count.
    for (file, lines) in [("record-map.tsv", 462), ("event-map.tsv", 659), ("not-carried.tsv", 267), ("counts.tsv", 43)]
    {
        assert_eq!(written[Path::new(file)].iter().filter(|byte| **byte == b'\n').count() - 1, lines, "{file}");
    }
}

#[test]
fn a_folder_that_does_not_pass_ends_with_1_and_every_fault_is_named_and_no_value() {
    let scratch = tempfile::tempdir().unwrap();
    let (new, report) = (scratch.path().join("new"), scratch.path().join("report"));
    copy("converted", &new);
    let faults =
        r#"CREATE TABLE "stray" ("id" TEXT); UPDATE "task" SET "status" = 'a word of nobody' WHERE "rowid" = 44"#;
    Connection::open(new.join("store-0.10.sqlite")).unwrap().execute_batch(faults).unwrap();
    std::fs::write(new.join("store.sqlite"), "").unwrap();
    let run = judged(&fixture("migrated"), &new, &report);
    let said = String::from_utf8(run.stdout).unwrap();
    assert_eq!(run.status.code(), Some(1), "{said}");
    for named in [
        "1\ta table is none of the engine's and is no component's\n",
        "1\ta column of a component's table does not hold the present value\n",
        "1\tthe file that tells a build of fwd where the store is now does not begin as it must\n",
    ] {
        assert!(said.contains(named), "{said}");
    }
    assert!(said.ends_with("The new folder does not pass\n"), "{said}");
    let report = listing(&report);
    assert!(String::from_utf8_lossy(&report[Path::new("verdict.json")]).contains("\"passed\":false"));
    for text in report.values().map(|bytes| String::from_utf8_lossy(bytes)).chain([said.into()]) {
        assert!(!text.contains("a word of nobody"), "{text}");
    }
}

#[test]
fn a_folder_with_a_database_that_was_not_closed_ends_with_2_and_leaves_no_verdict() {
    let scratch = tempfile::tempdir().unwrap();
    let [old, new, report] = ["old", "new", "report"].map(|name| scratch.path().join(name));
    copy("migrated", &old);
    copy("converted", &new);
    for store in [old.join("store.sqlite"), new.join("store.sqlite"), new.join("store-0.10.sqlite")] {
        for ending in ["-wal", "-shm", "-journal"] {
            let beside = PathBuf::from(format!("{}{ending}", store.display()));
            std::fs::write(&beside, "").unwrap();
            let run = judged(&old, &new, &report);
            assert_eq!(run.status.code(), Some(2), "{beside:?}");
            assert!(String::from_utf8(run.stderr).unwrap().contains(beside.to_str().unwrap()), "{beside:?}");
            assert!(!report.join("verdict.json").exists(), "{beside:?}");
            std::fs::remove_file(&beside).unwrap();
            std::fs::remove_dir_all(&report).unwrap();
        }
    }
}

#[test]
fn a_judged_folder_that_is_not_there_ends_with_2_and_leaves_no_verdict() {
    let scratch = tempfile::tempdir().unwrap();
    let [absent, report] = ["absent", "report"].map(|name| scratch.path().join(name));
    for (old, new) in [(&fixture("migrated"), &absent), (&absent, &fixture("converted"))] {
        let run = judged(old, new, &report);
        assert_eq!(run.status.code(), Some(2));
        assert!(String::from_utf8(run.stderr).unwrap().contains(absent.to_str().unwrap()));
        assert!(!report.join("verdict.json").exists());
    }
}

/// Written into, such a folder could lead the report over a judged store, by a link of the name of one of its files.
#[test]
fn a_report_folder_that_is_there_ends_with_2_and_it_and_the_store_that_it_links_to_stay_as_they_were() {
    let scratch = tempfile::tempdir().unwrap();
    let [new, report] = ["new", "report"].map(|name| scratch.path().join(name));
    copy("converted", &new);
    std::fs::create_dir(&report).unwrap();
    std::fs::write(report.join("verdict.json"), "the verdict of an earlier run").unwrap();
    std::fs::hard_link(new.join("store-0.10.sqlite"), report.join("report.txt")).unwrap();
    let before = (listing(&new), listing(&report));
    let run = judged(&fixture("migrated"), &new, &report);
    let said = String::from_utf8(run.stderr).unwrap();
    assert!((listing(&new), listing(&report)) == before, "the new store or the report folder is not as it was");
    assert_eq!(run.status.code(), Some(2), "{said}");
    assert!(said.contains(report.to_str().unwrap()), "{said}");
}
