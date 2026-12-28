//! What the judge answers held to what was made, with a program that stands in for it.

use tempfile::TempDir;

use super::*;
use crate::files::sha256_of;
use crate::fwd::commons::table::TABLE;
use crate::testing::stand_in::StandIn;

const OLD: &str = "store.sqlite";
const NEW: &str = "store-0.10.sqlite";

/// What is required of the judgement of a pair whose maps have two lines, by `judge` with `alter` done to the
/// checksums that this side has of the two stores.
fn judged(
    judge: &Program,
    stop: Stop,
    alter: impl FnOnce(&mut [String; 2]),
) -> (TempDir, Report, Result<(), JudgeError>) {
    let scratch = TempDir::new().unwrap();
    let [old, new, of_the_run] = ["old", "new", "report"].map(|name| scratch.path().join(name));
    for (folder, store) in [(&old, OLD), (&new, NEW)] {
        fs::create_dir(folder).unwrap();
        fs::write(folder.join(store), store).unwrap();
    }
    let report = Report::begin(of_the_run).unwrap();
    for table in ACCOUNTS_OF_THE_RECORDS {
        fs::write(report.path(table), "old\tnew\na\tb\nc\td\n").unwrap();
    }
    let mut sums = [old.join(OLD), new.join(NEW)].map(|store| sha256_of(&store).unwrap());
    alter(&mut sums);
    let pair = Pair { old: &old, old_store: &sums[0], new: &new, new_store: &sums[1] };
    let done = require_passed(judge, &pair, &report, stop);
    (scratch, report, done)
}

fn after(script: &str) -> Result<(), JudgeError> {
    judged(&StandIn::for_the_judge().on("judge", script).program(), Stop::NEVER, |_| {}).2
}

#[test]
fn a_judge_that_passes_the_pair_with_the_same_maps_is_taken_at_its_word() {
    let judge = StandIn::for_the_judge();
    let (scratch, report, done) = judged(&judge.program(), Stop::NEVER, |_| {});
    done.unwrap();
    let at = |name: &str| scratch.path().join(name).display().to_string();
    let [old, new, table, own] = ["old", "new", "report/definitions.tsv", "report/judge"].map(at);
    assert_eq!(judge.calls(), [format!("--old {old} --new {new} --definitions {table} --report {own}")]);
    assert_eq!(fs::read_to_string(report.path("definitions.tsv")).unwrap(), TABLE);
    assert_eq!(fs::read_to_string(report.path("judge.txt")).unwrap(), "The new folder passes\n");
}

/// The program is gone, so to start it would fail.
#[test]
fn a_judge_is_not_started_where_the_run_is_to_end() {
    let judge = StandIn::for_the_judge();
    let program = judge.program();
    fs::remove_file(judge.path()).unwrap();
    let (.., stopped) = judged(&program, Stop::when(&|| true), |_| {});
    assert!(matches!(stopped, Err(JudgeError::Waiting(Waiting::Stopped(_)))), "{stopped:?}");
}

#[test]
fn a_judge_does_not_print_into_a_file_that_is_in_the_report_already() {
    let scratch = TempDir::new().unwrap();
    let store = scratch.path().join(OLD);
    fs::write(&store, "a store").unwrap();
    let report = Report::begin(scratch.path().join("report")).unwrap();
    fs::hard_link(&store, report.path("judge.txt")).unwrap();
    let judge = StandIn::for_the_judge();
    let pair = Pair { old: scratch.path(), old_store: "", new: scratch.path(), new_store: "" };
    let refused = require_passed(&judge.program(), &pair, &report, Stop::NEVER);
    assert_eq!(fs::read_to_string(&store).unwrap(), "a store");
    assert!(matches!(&refused, Err(JudgeError::Io { path, .. }) if path.ends_with("judge.txt")), "{refused:?}");
    assert!(judge.calls().is_empty());
}

#[test]
fn a_judge_that_does_not_say_that_the_pair_passes_refuses_it() {
    for status in [1, 2, 3] {
        let refused = after(&format!("status={status}"));
        assert!(matches!(&refused, Err(JudgeError::Status(ended)) if ended.code() == Some(status)), "{refused:?}");
    }
    assert!(matches!(after("kill -KILL $$"), Err(JudgeError::Status(_))));
    let no_verdict = after("rm \"$report/verdict.json\"");
    assert!(matches!(&no_verdict, Err(JudgeError::NoVerdict { path, .. }) if path.ends_with("judge/verdict.json")));
    for not_whole in ["", "passed", "{\"passed\": true}"] {
        let refused = after(&format!("printf '%s' '{not_whole}' > \"$report/verdict.json\""));
        assert!(matches!(refused, Err(JudgeError::NotAVerdict { .. })), "{not_whole}: {refused:?}");
    }
    let not_passed =
        after("sed 's/true/false/' \"$report/verdict.json\" > \"$here/v\"; mv \"$here/v\" \"$report/verdict.json\"");
    assert!(matches!(not_passed, Err(JudgeError::NotPassed)), "{not_passed:?}");
}

#[test]
fn a_verdict_on_another_store_refuses_the_pair() {
    for (nth, store) in ["old", "new"].into_iter().enumerate() {
        let judge = StandIn::for_the_judge();
        let (.., refused) = judged(&judge.program(), Stop::NEVER, |sums| sums[nth] = "0".repeat(64));
        assert!(matches!(&refused, Err(JudgeError::AnotherStore { which, .. }) if *which == store), "{refused:?}");
    }
}

#[test]
fn a_map_or_a_list_that_is_not_the_judges_refuses_the_pair_with_what_is_apart() {
    for table in ACCOUNTS_OF_THE_RECORDS {
        for (lines, apart) in [
            ("a\\tb\\n", (1, 0, r#""c\td""#)),
            ("a\\tb\\nc\\td\\ne\\tf\\n", (0, 1, r#""e\tf""#)),
            // The new ids of two records exchanged, and the two lines.
            ("a\\td\\nc\\tb\\n", (2, 2, r#""a\tb""#)),
            ("c\\td\\na\\tb\\n", (0, 0, "")),
        ] {
            let refused = after(&format!("printf 'old\\tnew\\n{lines}' > \"$report/{table}\""));
            let Err(JudgeError::AnotherAccount { table: named, here, there, first }) = &refused else {
                panic!("{table} of {lines}: {refused:?}")
            };
            assert_eq!((*named, *here, *there), (table, apart.0, apart.1), "{lines}");
            assert!(first.ends_with(apart.2), "{first}");
        }
        let gone = after(&format!("rm \"$report/{table}\""));
        assert!(matches!(&gone, Err(JudgeError::Io { path, .. }) if path.ends_with(table)), "{gone:?}");
    }
}
