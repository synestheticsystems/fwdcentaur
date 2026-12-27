//! The judge, which decides whether a new data folder may be used. It is a program of its own that shares nothing
//! with this one and works out from the two folders alone what this one must have done. So beside its verdict its
//! maps count: where they are not the ones that were made here, one of the two is wrong.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::ExitStatus;

use serde::Deserialize;

use crate::programs::{in_words, Program, Running, Waiting};
use crate::report::{Report, ReportError, ACCOUNTS_OF_THE_RECORDS, DEFINITIONS};
use crate::stop::Stop;

/// In the folder of the report: that of the judge's own, and what it printed.
const REPORT: &str = "judge";
const PRINTED: &str = "judge.txt";
/// In its own.
const VERDICT: &str = "verdict.json";

#[derive(Debug, thiserror::Error)]
pub enum JudgeError {
    #[error("the judge does not pass the new folder: it ended with {}, and what it met is in its report", in_words(*.0))]
    Status(ExitStatus),
    #[error("the judge ended with status 0, and its {path} cannot be read: {error}")]
    NoVerdict { path: PathBuf, error: std::io::Error },
    #[error("the judge's {path} is no verdict: {error}")]
    NotAVerdict { path: PathBuf, error: serde_json::Error },
    #[error("the judge ended with status 0, and its verdict does not say that the new folder passes")]
    NotPassed,
    #[error(
        "the judge read another {which} store than the one it was given: {read} is what it read, {given} the one here"
    )]
    AnotherStore { which: &'static str, read: String, given: String },
    #[error("{table} is not the judge's: {here} line(s) stand here alone and {there} in the judge's alone{first}")]
    AnotherAccount { table: &'static str, here: usize, there: usize, first: String },
    #[error("{path}: {error}")]
    Io { path: PathBuf, error: std::io::Error },
    #[error(transparent)]
    Report(#[from] ReportError),
    #[error(transparent)]
    Waiting(#[from] Waiting),
}

/// The two data folders with the SHA-256 of the store in each.
pub struct Pair<'a> {
    pub old: &'a Path,
    pub old_store: &'a str,
    pub new: &'a Path,
    pub new_store: &'a str,
}

#[derive(Deserialize)]
struct Verdict {
    passed: bool,
    old_store_sha256: String,
    new_store_sha256: String,
}

/// Has `judge` judge `pair`, and requires that it passes it, that it read those two stores, and that it gives of
/// every record and event the account that `report` gives. The table that it is given, what it writes and what it
/// prints are left in the report. It is not started where the run is asked to end by then.
pub fn require_passed(judge: &Program, pair: &Pair, report: &Report, stop: Stop) -> Result<(), JudgeError> {
    report.for_the_judge()?;
    let folder = report.path(REPORT);
    let printed = report.path(PRINTED);
    let io = |error| JudgeError::Io { path: printed.clone(), error };
    // One that is there already could be one of the stores by another name.
    let output = File::create_new(&printed).map_err(io)?;
    let mut command = judge.command();
    command.arg("--old").arg(pair.old).arg("--new").arg(pair.new);
    command.arg("--definitions").arg(report.path(DEFINITIONS)).arg("--report").arg(&folder);
    command.stdout(output.try_clone().map_err(io)?).stderr(output);
    // Since the last look the new store was closed, its checksum taken, and the other files laid beside it.
    stop.look().map_err(Waiting::from)?;
    let mut running = Running::start(command).map_err(|error| JudgeError::Io { path: judge.path.clone(), error })?;
    let status = running.wait(stop)?;
    if !status.success() {
        return Err(JudgeError::Status(status));
    }

    let path = folder.join(VERDICT);
    let verdict = match fs::read(&path) {
        Ok(verdict) => verdict,
        Err(error) => return Err(JudgeError::NoVerdict { path, error }),
    };
    let verdict: Verdict = serde_json::from_slice(&verdict).map_err(|error| JudgeError::NotAVerdict { path, error })?;
    if !verdict.passed {
        return Err(JudgeError::NotPassed);
    }
    for (which, read, given) in
        [("old", verdict.old_store_sha256, pair.old_store), ("new", verdict.new_store_sha256, pair.new_store)]
    {
        if read != given {
            return Err(JudgeError::AnotherStore { which, read, given: given.to_owned() });
        }
    }
    ACCOUNTS_OF_THE_RECORDS.into_iter().try_for_each(|table| require_the_same(table, report, &folder))
}

fn require_the_same(table: &'static str, report: &Report, of_the_judge: &Path) -> Result<(), JudgeError> {
    let read = |path: PathBuf| fs::read_to_string(&path).map_err(|error| JudgeError::Io { path, error });
    let (here, there) = (read(report.path(table))?, read(of_the_judge.join(table))?);
    if here == there {
        return Ok(());
    }
    let [here, there] = [&here, &there].map(|text| text.lines().collect::<BTreeSet<_>>());
    let alone: BTreeSet<_> = here.difference(&there).collect();
    let first = alone.first().copied().or_else(|| there.difference(&here).next());
    Err(JudgeError::AnotherAccount {
        table,
        here: alone.len(),
        there: there.difference(&here).count(),
        // Lines of the same words in another order are none of either's alone.
        first: first.map_or_else(String::new, |line| format!(", the first of them {line:?}")),
    })
}

#[cfg(test)]
mod tests;
