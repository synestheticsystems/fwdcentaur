//! The converter with the two programs it stands between, each as this workspace builds it: the judge, which passes
//! what it made, and fwd, which serves it.

mod found;
mod judged;
mod printed;
mod served;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;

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

/// The program `name` of another crate of the workspace, as its sources stand. Cargo builds it for the tests of the
/// whole workspace and not for those of this crate alone, where one that an earlier build left would be tested in its
/// place, so the tests that run it have cargo build it themselves.
fn program(name: &str) -> PathBuf {
    static BUILT: LazyLock<PathBuf> = LazyLock::new(|| {
        let folder = Path::new(env!("CARGO_BIN_EXE_fwd-store-convert-0-10")).parent().unwrap();
        // The folder has the name of its profile, but for this one.
        let profile = match folder.file_name().unwrap().to_str().unwrap() {
            "debug" => "dev",
            named => named,
        };
        let mut cargo = Command::new(env!("CARGO"));
        cargo.args(["build", "--locked", "-p", "fwd", "-p", "fwd-store-judge-0-10", "--profile", profile]);
        let build = cargo.arg("--target-dir").arg(folder.parent().unwrap()).output().unwrap();
        assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
        folder.to_owned()
    });
    BUILT.join(name)
}
