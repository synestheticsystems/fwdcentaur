//! The command, run as a person runs it.

use std::path::Path;
use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_fwd-store-convert-0-10")).args(args).output().unwrap()
}

#[test]
fn version_is_printed_with_no_other_argument() {
    let run = run(&["--version"]);
    assert!(run.status.success());
    assert_eq!(
        String::from_utf8(run.stdout).unwrap(),
        concat!("fwd-store-convert-0-10 ", env!("CARGO_PKG_VERSION"), "\n")
    );
}

#[test]
fn survey_prints_what_a_folder_holds_and_fails_with_the_reason_where_it_is_refused() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/store-c8df01cc");
    let read = run(&["survey", "--from", fixtures.join("migrated").to_str().unwrap()]);
    assert!(read.status.success(), "{}", String::from_utf8_lossy(&read.stderr));
    assert!(String::from_utf8(read.stdout).unwrap().starts_with("729 records, 928 events\n"));

    let refused = run(&["survey", "--from", fixtures.join("recipe").to_str().unwrap()]);
    assert!(!refused.status.success());
    assert!(refused.stdout.is_empty());
    let reason = String::from_utf8(refused.stderr).unwrap();
    assert!(reason.contains("recipe has no projects.toml, so it is not a fwd data folder"), "{reason}");
}
