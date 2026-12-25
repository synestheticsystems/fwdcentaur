//! What a program or a script that runs the judge goes by: its arguments, its last words and its status.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/store-c8df01cc/migrated")
}

fn run(arguments: &[(&str, &Path)]) -> Output {
    let mut judge = Command::new(env!("CARGO_BIN_EXE_fwd-store-judge-0-10"));
    for (name, path) in arguments {
        judge.arg(name).arg(path);
    }
    judge.output().unwrap()
}

fn definitions() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src/definitions/definitions.tsv")
}

/// Every file of the folder with what is in it.
fn listing(folder: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files.extend(listing(&path));
        } else {
            files.insert(path.clone(), std::fs::read(&path).unwrap());
        }
    }
    files
}

#[test]
fn the_version_is_told_alone_and_with_no_other_argument() {
    let judge = Path::new(env!("CARGO_BIN_EXE_fwd-store-judge-0-10"));
    let told = Command::new(judge).arg("--version").output().unwrap();
    assert!(told.status.success());
    let version = concat!("fwd-store-judge-0-10 ", env!("CARGO_PKG_VERSION"), "\n");
    assert_eq!(String::from_utf8(told.stdout).unwrap(), version);
    assert_eq!(Command::new(judge).args(["--version", "--old"]).output().unwrap().status.code(), Some(2));
}

#[test]
fn a_folder_that_does_not_pass_ends_with_1_and_one_that_cannot_be_judged_with_2() {
    let scratch = tempfile::tempdir().unwrap();
    let (new, report) = (scratch.path().join("new"), scratch.path().join("report"));
    std::fs::create_dir(&new).unwrap();
    // A store in the former format stands where one in the new format must.
    std::fs::copy(fixture().join("store.sqlite"), new.join("store-0.10.sqlite")).unwrap();
    let (old, table) = (fixture(), definitions());
    let arguments = [("--old", &*old), ("--new", &*new), ("--definitions", &*table), ("--report", &*report)];
    let before = (listing(&old), listing(&new));
    let judged = run(&arguments);
    assert!((listing(&old), listing(&new)) == before, "a folder that was judged is not as it was");
    let first = listing(&report);
    run(&arguments);
    assert!(listing(&report) == first, "two runs on one pair do not write one report");
    let said = String::from_utf8(judged.stdout).unwrap();
    assert_eq!(judged.status.code(), Some(1), "{said}");
    assert!(said.ends_with("The new folder does not pass\n"), "{said}");
    assert!(std::fs::read_to_string(report.join("verdict.json")).unwrap().contains("\"passed\":false"));

    std::fs::write(new.join("store-0.10.sqlite-wal"), "").unwrap();
    let judged = run(&arguments);
    assert_eq!(judged.status.code(), Some(2));
    assert!(String::from_utf8(judged.stderr).unwrap().contains("store-0.10.sqlite-wal"));
    assert!(!report.join("verdict.json").exists(), "a verdict of the run before");
}

#[test]
fn two_stores_that_pass_end_with_0_and_are_left_as_they_were() {
    let scratch = tempfile::tempdir().unwrap();
    let (old, new) = (scratch.path().join("old.sqlite"), scratch.path().join("new.sqlite"));
    std::fs::copy(fixture().join("store.sqlite"), &old).unwrap();
    std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/carried/store-0.10.sqlite"), &new).unwrap();
    let before = listing(scratch.path());
    let table = definitions();
    let arguments = [("--old", &*old), ("--new", &*new), ("--definitions", &*table)];
    let judged = run(&arguments);
    let said = String::from_utf8(judged.stdout).unwrap();
    assert_eq!(judged.status.code(), Some(0), "{said}");
    let last_words = "The new store passes\nThis judges a store and not a data folder: it is not the whole judge\n";
    assert!(said.ends_with(last_words), "{said}");
    assert!(listing(scratch.path()) == before, "a store that was judged is not as it was, or a file stands beside it");

    for store in ["old", "new"] {
        for ending in ["wal", "shm", "journal"] {
            let beside = format!("{store}.sqlite-{ending}");
            std::fs::write(scratch.path().join(&beside), "").unwrap();
            let judged = run(&arguments);
            assert_eq!(judged.status.code(), Some(2), "{beside}");
            assert!(String::from_utf8(judged.stderr).unwrap().contains(&beside), "{beside}");
            std::fs::remove_file(scratch.path().join(&beside)).unwrap();
        }
    }
}
