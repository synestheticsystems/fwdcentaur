//! The converter with the two programs it stands between, each as this workspace builds it: the judge, which passes
//! what it made, and fwd, which serves it.

mod found;
mod judged;
mod served;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

/// One of the fixture's data folders.
fn fixture(folder: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/store-c8df01cc").join(folder)
}

/// Every file in `folder`, by its path from there, with what is in it.
fn listing(folder: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    for entry in fs::read_dir(folder).unwrap().map(Result::unwrap) {
        let (path, name) = (entry.path(), PathBuf::from(entry.file_name()));
        if path.is_dir() {
            files.extend(listing(&path).into_iter().map(|(below, bytes)| (name.join(below), bytes)));
        } else {
            files.insert(name, fs::read(path).unwrap());
        }
    }
    files
}

/// The program `name` of another crate of the workspace, which stands beside the converter's own.
///
/// # Panics
/// Where it is not there, or a source that it was built of has changed since. Cargo builds another crate's program
/// for the tests of the whole workspace and not for those of this crate alone, and a program that an earlier run
/// left would be tested in the place of the one that stands in the sources.
fn program(name: &str) -> PathBuf {
    let program = Path::new(env!("CARGO_BIN_EXE_fwd-store-convert-0-10")).with_file_name(name);
    let changed = |path: &Path| fs::metadata(path).and_then(|file| file.modified());
    let Ok(built) = changed(&program) else { panic!("{program:?} is not there: `cargo build --workspace` makes it") };
    let stale = |source: &PathBuf| changed(source).unwrap_or_else(|_| SystemTime::now()) > built;
    if let Some(source) = sources(&program).iter().find(|source| stale(source)) {
        panic!("{program:?} was built before {source:?} changed: `cargo build --workspace` makes it anew");
    }
    program
}

/// The Rust sources of this workspace that `program` was built of, as cargo says in a file beside it.
fn sources(program: &Path) -> Vec<PathBuf> {
    let told = fs::read_to_string(program.with_extension("d")).unwrap();
    let (_, sources) = told.split_once(": ").expect("the program, and what it was built of");
    // A space that stands in a path is written with a backslash before it.
    let sources = sources.replace("\\ ", "\0");
    let sources = sources.split_whitespace().map(|source| PathBuf::from(source.replace('\0', " ")));
    let sources: Vec<PathBuf> = sources.filter(|source| source.extension().is_some_and(|kind| kind == "rs")).collect();
    assert!(!sources.is_empty(), "{told}");
    sources
}

/// The command of the judge on two data folders, with its report in `report`.
fn judge(old: &Path, new: &Path, report: &Path) -> Command {
    let mut judge = Command::new(program("fwd-store-judge-0-10"));
    let definitions = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/fwd/commons/definitions.tsv");
    for (name, path) in [("--old", old), ("--new", new), ("--definitions", &*definitions), ("--report", report)] {
        judge.arg(name).arg(path);
    }
    judge
}
