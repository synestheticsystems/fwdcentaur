//! Decides whether a data folder of fwd's whose store was carried over from the format of Ankurah c8df01cc to
//! that of 0.10.2 holds what the old one held. What it checks and what it allows is in the crate's README.md.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

#[cfg(test)]
mod carried;
mod comparison;
mod definitions;
mod findings;
mod folder;
mod judgement;
#[cfg(test)]
mod kept_pair;
#[cfg(test)]
mod published_file;
mod soundness;
mod store;

use definitions::{Table, TableError};
use folder::{DataFolder, FolderError};
use judgement::report::{ReportError, ReportFolder};
use judgement::Judgement;
use store::{FileError, StoreFile};

const USAGE: &str = "\
usage: fwd-store-judge-0-10 --old <old data folder> --new <new data folder> --definitions <the table> --report <folder>
       fwd-store-judge-0-10 --old <old store file> --new <new store file> --definitions <the table>
       fwd-store-judge-0-10 --version";

#[derive(Debug, thiserror::Error)]
enum JudgeError {
    #[error("{USAGE}")]
    Arguments,
    #[error("{path}: {source}")]
    Definitions { path: PathBuf, source: std::io::Error },
    #[error(transparent)]
    Table(#[from] TableError),
    #[error(transparent)]
    Store(#[from] FileError),
    #[error(transparent)]
    Folder(#[from] FolderError),
    #[error(transparent)]
    Report(#[from] ReportError),
}

struct Arguments {
    old: PathBuf,
    new: PathBuf,
    definitions: PathBuf,
    /// Given where two data folders are judged and not two stores.
    report: Option<PathBuf>,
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
        Some(Self { old: old?, new: new?, definitions: definitions?, report })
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

/// Judges what the arguments name and answers whether the new may stand for the old.
fn run(given: Vec<OsString>) -> Result<bool, JudgeError> {
    let arguments = Arguments::parse(given.into_iter()).ok_or(JudgeError::Arguments)?;
    // First, so that no verdict of an earlier report outlasts a judgement that comes to no end.
    let report = match &arguments.report {
        Some(path) => Some(ReportFolder::make(path, [&arguments.old, &arguments.new])?),
        None => None,
    };
    let definitions = std::fs::read(&arguments.definitions)
        .map_err(|source| JudgeError::Definitions { path: arguments.definitions.clone(), source })?;
    let table = Table::read(&definitions)?;
    match &report {
        Some(report) => judge_folders(&arguments, report, &table),
        None => judge_stores(&arguments, &table),
    }
}

/// Writes the whole judgement into the report's folder and prints which checks do not hold.
fn judge_folders(arguments: &Arguments, report: &ReportFolder, table: &Table) -> Result<bool, JudgeError> {
    let (old, new) = (DataFolder::read(&arguments.old)?, DataFolder::read(&arguments.new)?);
    let judgement = judgement::judge_folders(&old, &new, table)?;
    report.write(&judgement, (&old, &new), table)?;
    for (check, places) in judgement.failed_checks() {
        println!("{places}\t{}", check.says());
    }
    println!("The report is in {}", report.path().display());
    println!("{}", verdict("folder", &judgement));
    Ok(judgement.passes())
}

fn judge_stores(arguments: &Arguments, table: &Table) -> Result<bool, JudgeError> {
    let (old, new) = (StoreFile::open(&arguments.old)?, StoreFile::open(&arguments.new)?);
    let judgement = judgement::judge_stores(&old, &new, table)?;
    print!("{judgement}");
    println!("{}", verdict("store", &judgement));
    println!("This judges a store and not a data folder: it is not the whole judge");
    Ok(judgement.passes())
}

fn verdict(what: &str, judgement: &Judgement) -> String {
    format!("The new {what} {}", if judgement.passes() { "passes" } else { "does not pass" })
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use super::Arguments;

    fn parsed(line: &str) -> Option<Arguments> {
        Arguments::parse(line.split(' ').map(OsString::from))
    }

    #[test]
    fn each_file_is_named_once_in_any_order() {
        let arguments = parsed("--definitions c --old a --new b").unwrap();
        assert_eq!(
            [arguments.old, arguments.new, arguments.definitions].map(|path| path.into_os_string()),
            ["a", "b", "c"]
        );
        assert!(arguments.report.is_none());
        let of_folders = parsed("--report d --definitions c --old a --new b").unwrap();
        assert_eq!(of_folders.report, Some("d".into()));
        for line in
            ["--old a --new b", "--old a --new b --definitions", "--old a --old a --new b --definitions c", "a b c"]
        {
            assert!(parsed(line).is_none(), "{line}");
        }
    }
}
