//! Decides whether a data folder of fwd's whose store was carried over from the format of Ankurah c8df01cc to
//! that of 0.10.2 holds what the old one held. What it checks and what it allows is in the crate's README.md.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

mod comparison;
mod definitions;
mod findings;
mod folder;
mod json_text;
mod judgement;
mod sha256;
mod soundness;
mod store;
#[cfg(test)]
mod test_stores;

use definitions::{DefinitionTable, DefinitionTableError};
use findings::Side;
use folder::{DataFolder, FolderError};
use judgement::report::{ReportError, ReportFolder};

const USAGE: &str = "\
usage: fwd-store-judge-0-10 --old <old data folder> --new <new data folder> --definitions <the table>
                            --report <a folder that is not there>
       fwd-store-judge-0-10 --version";

#[derive(Debug, thiserror::Error)]
enum JudgeError {
    #[error("{USAGE}")]
    Arguments,
    #[error("{path}: {source}")]
    Definitions { path: PathBuf, source: std::io::Error },
    #[error(transparent)]
    DefinitionTable(#[from] DefinitionTableError),
    #[error(transparent)]
    Folder(#[from] FolderError),
    #[error(transparent)]
    Report(#[from] ReportError),
}

struct Arguments {
    old: PathBuf,
    new: PathBuf,
    definitions: PathBuf,
    report: PathBuf,
}

impl Arguments {
    fn parse(mut given: impl Iterator<Item = OsString>) -> Option<Self> {
        let (mut old, mut new, mut definitions, mut report) = (None, None, None, None);
        while let Some(name) = given.next() {
            let place = match name.to_str()? {
                "--old" => &mut old,
                "--new" => &mut new,
                "--definitions" => &mut definitions,
                "--report" => &mut report,
                _ => return None,
            };
            if place.replace(PathBuf::from(given.next()?)).is_some() {
                return None;
            }
        }
        Some(Self { old: old?, new: new?, definitions: definitions?, report: report? })
    }
}

fn main() -> ExitCode {
    let given: Vec<OsString> = std::env::args_os().skip(1).collect();
    if given == ["--version"] {
        println!("{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    match run(given) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(2)
        }
    }
}

/// Judges the folders that the arguments name, writes the whole judgement into the report's folder and prints which
/// checks do not hold. Answers whether the new folder may stand for the old.
fn run(given: Vec<OsString>) -> Result<bool, JudgeError> {
    let arguments = Arguments::parse(given.into_iter()).ok_or(JudgeError::Arguments)?;
    // First, so that a report that has no place is refused before the stores are read.
    let report = ReportFolder::make(&arguments.report, [&arguments.old, &arguments.new])?;
    let definitions = std::fs::read(&arguments.definitions)
        .map_err(|source| JudgeError::Definitions { path: arguments.definitions.clone(), source })?;
    let table = DefinitionTable::read(&definitions)?;
    let (old, new) = (DataFolder::read(&arguments.old, Side::Old)?, DataFolder::read(&arguments.new, Side::New)?);
    let judgement = judgement::judge(&old, &new, &table)?;
    report.write(&judgement, (&old, &new), &table)?;
    for (check, places) in judgement.failed_checks() {
        println!("{places}\t{}", check.says());
    }
    println!("The report is in {}", report.path().display());
    println!("{}", judgement.verdict());
    Ok(judgement.passes())
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::path::PathBuf;

    use super::Arguments;

    fn parsed(line: &str) -> Option<Arguments> {
        Arguments::parse(line.split(' ').map(OsString::from))
    }

    #[test]
    fn each_path_is_named_once_in_any_order() {
        let arguments = parsed("--report d --definitions c --old a --new b").unwrap();
        let named = [arguments.old, arguments.new, arguments.definitions, arguments.report];
        assert_eq!(named.map(PathBuf::into_os_string), ["a", "b", "c", "d"]);
        for line in [
            "--old a --new b --definitions c",
            "--old a --new b --definitions c --report",
            "--old a --old a --new b --definitions c --report d",
            "a b c d",
        ] {
            assert!(parsed(line).is_none(), "{line}");
        }
    }
}
