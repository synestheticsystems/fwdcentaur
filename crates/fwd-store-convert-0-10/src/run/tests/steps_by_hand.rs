//! The table by which a person finds what to do after `scripts/cutover.py` undid a conversion that failed, held to
//! what a run says. It quotes the words, so one that is said otherwise would be looked up in vain.

use std::os::unix::process::ExitStatusExt;
use std::process::ExitStatus;

use super::*;
use crate::carry::c8df01cc::shapes::{Id32, PropertyId};
use crate::carry::translation::CannotCarry;

#[test]
fn what_a_run_says_is_quoted_in_the_table_of_what_is_to_be_done() {
    let limit = Duration::from_secs(300);
    let project = || "b24e7d08-95a1-4f36-9c60-7e18d3a2f54b".to_owned();
    let [status, signal] = [1 << 8, libc::SIGKILL].map(ExitStatus::from_raw);
    let [stands, over] = [1, 2].map(|byte| Id32([byte; 32]));
    let value_turns = CannotCarry::ValueTurns { property: PropertyId::Id, stands, over };
    let both = FolderError::BothStores { old: "fwd/store.sqlite".into(), new: "fwd/store-0.10.sqlite".into() };
    let of_the_new_one = FolderError::Busy("fwd/store-0.10.sqlite-wal".into());
    let said: [(String, &[&str]); 12] = [
        (FolderError::Busy("fwd/store.sqlite-wal".into()).to_string(), &["store.sqlite-wal is beside a database"]),
        (both.to_string(), &["store-0.10.sqlite are both there"]),
        (of_the_new_one.to_string(), &["store-0.10.sqlite-wal is beside a database"]),
        (FolderError::Changed("fwd/projects.toml".into()).to_string(), &["is not as it was when the run began"]),
        (Stopped.to_string(), &["the run was asked to end before it was done"]),
        (OldBuildError::NoAnswer { project: project(), limit }.to_string(), &["gave no answer"]),
        (OldBuildError::DaemonSilent(limit).to_string(), &["the old build's daemon did not answer"]),
        (OldBuildError::DaemonStays(limit).to_string(), &["did not end"]),
        (OldBuildError::Failed { project: project(), status }.to_string(), &["ended with"]),
        (OldBuildError::DaemonEnded(status).to_string(), &["ended with"]),
        (OldBuildError::DaemonEnded(signal).to_string(), &["ended with"]),
        (value_turns.to_string(), &["is that of event", "which stands over event", "by its id alone"]),
    ];
    let table = table_of_the_runs_undone();
    // What a person looks up stands in the first column.
    let looked_up: String = table.lines().filter_map(|line| line.strip_prefix("| ")?.split(" | ").next()).collect();
    for (said, quoted) in said {
        for words in quoted {
            assert!(said.contains(words), "{words:?} in {said}");
            assert!(looked_up.contains(&format!("`{words}`")), "{words:?} in {looked_up}");
        }
    }
}

/// Where the judge does not pass a folder, `refusals.txt` has the one sentence that it did not, and a folder that is
/// refused as it is opened has no report.
#[test]
fn the_row_for_a_conversion_that_failed_sends_a_person_to_the_files_that_a_refused_run_leaves() {
    let table = table_of_the_runs_undone();
    let row = table.lines().find(|line| line.starts_with("| `the conversion failed`")).expect("a row for it");
    for named in ["`refusals.txt`", "`judge.txt`", "the folder `judge`", "has no report"] {
        assert!(row.contains(named), "{named} in {row}");
    }
}

fn table_of_the_runs_undone() -> String {
    let steps = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/cutover-ankurah-0.10-by-hand.md");
    let steps = fs::read_to_string(steps).unwrap();
    let (_, table) = steps.split_once("\n## When a run undid itself\n").expect("the section with the table");
    let (table, _) = table.split_once("\n## ").expect("a section after it");
    table.to_owned()
}
