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
fn survey_prints_what_becomes_of_a_folder_and_fails_with_the_reason_where_it_is_refused() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/store-c8df01cc");
    let scratch = tempfile::TempDir::new().unwrap();
    let survey = |folder: &str, report: &str| {
        let (from, report) = (fixtures.join(folder), scratch.path().join(report));
        run(&["survey", "--from", from.to_str().unwrap(), "--report", report.to_str().unwrap()])
    };
    let read = survey("migrated", "of-migrated");
    assert!(read.status.success(), "{}", String::from_utf8_lossy(&read.stderr));
    let text = String::from_utf8(read.stdout).unwrap();
    assert!(
        text.starts_with("729 records, 928 events\n") && text.contains("what is carried and what is not"),
        "{text}"
    );
    assert!(scratch.path().join("of-migrated/record-map.tsv").is_file());

    for (folder, why) in [
        ("recipe", "recipe has no projects.toml, so it is not a fwd data folder"),
        ("unmigrated", "is of no kind that fwd writes, and 3 more such"),
    ] {
        let refused = survey(folder, folder);
        assert!(!refused.status.success());
        assert!(refused.stdout.is_empty());
        let reason = String::from_utf8(refused.stderr).unwrap();
        assert!(reason.contains(why), "{reason}");
    }
}

#[test]
fn convert_store_makes_a_store_out_of_one_and_prints_what_became_of_it() {
    let store = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/store-c8df01cc/migrated/store.sqlite");
    let scratch = tempfile::TempDir::new().unwrap();
    let [to, report] = ["store-0.10.sqlite", "report"].map(|name| scratch.path().join(name));
    let [from, to, report] = [&store, &to, &report].map(|path| path.to_str().unwrap());
    let made = run(&["convert-store", "--from", from, "--to", to, "--report", report]);
    assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
    assert!(String::from_utf8(made.stdout).unwrap().starts_with("729 records, 928 events\n"));
    assert!(std::fs::read(to).unwrap().starts_with(b"SQLite format 3\0"));
}
