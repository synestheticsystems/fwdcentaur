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
    let said: [(String, &[&str]); 8] = [
        (FolderError::Busy("fwd/store.sqlite-wal".into()).to_string(), &["store.sqlite-wal is beside a database"]),
        (OldBuildError::NoAnswer { project: project(), limit }.to_string(), &["gave no answer"]),
        (OldBuildError::DaemonSilent(limit).to_string(), &["did not answer"]),
        (OldBuildError::DaemonStays(limit).to_string(), &["did not end"]),
        (OldBuildError::Failed { project: project(), status }.to_string(), &["ended with"]),
        (OldBuildError::DaemonEnded(status).to_string(), &["ended with"]),
        (OldBuildError::DaemonEnded(signal).to_string(), &["ended with"]),
        (value_turns.to_string(), &["is that of event", "which stands over event", "by its id alone"]),
    ];
    let steps = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/cutover-ankurah-0.10-by-hand.md");
    let steps = fs::read_to_string(steps).unwrap();
    let (_, table) = steps.split_once("\n## When `forward` undid itself\n").expect("the section with the table");
    let (table, _) = table.split_once("\n## ").expect("a section after it");
    // What a person looks up stands in the first column.
    let looked_up: String = table.lines().filter_map(|line| line.strip_prefix("| ")?.split(" | ").next()).collect();
    for (said, quoted) in said {
        for words in quoted {
            assert!(said.contains(words), "{words:?} in {said}");
            assert!(looked_up.contains(&format!("`{words}`")), "{words:?} in {looked_up}");
        }
    }
}
