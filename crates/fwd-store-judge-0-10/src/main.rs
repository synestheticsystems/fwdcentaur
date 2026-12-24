//! Decides whether a store of fwd's that was carried over from the format of Ankurah c8df01cc to that of
//! 0.10.2 holds what the old one held. What it checks and what it allows is in the crate's README.md.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

#[cfg(test)]
mod carried;
mod comparison;
mod definitions;
mod findings;
mod judgement;
#[cfg(test)]
mod published_file;
mod soundness;
mod store;

use definitions::{Table, TableError};
use store::{FileError, StoreFile};

const USAGE: &str =
    "usage: fwd-store-judge-0-10 --old <old store file> --new <new store file> --definitions <the table>";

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
}

struct Arguments {
    old: PathBuf,
    new: PathBuf,
    definitions: PathBuf,
}

impl Arguments {
    fn parse(mut given: impl Iterator<Item = OsString>) -> Option<Self> {
        let (mut old, mut new, mut definitions) = (None, None, None);
        while let Some(name) = given.next() {
            let place = match name.to_str()? {
                "--old" => &mut old,
                "--new" => &mut new,
                "--definitions" => &mut definitions,
                _ => return None,
            };
            if place.replace(PathBuf::from(given.next()?)).is_some() {
                return None;
            }
        }
        Some(Self { old: old?, new: new?, definitions: definitions? })
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(2)
        }
    }
}

/// Prints the judgement and answers whether the new store may stand for the old one.
fn run() -> Result<bool, JudgeError> {
    let arguments = Arguments::parse(std::env::args_os().skip(1)).ok_or(JudgeError::Arguments)?;
    let definitions = std::fs::read(&arguments.definitions)
        .map_err(|source| JudgeError::Definitions { path: arguments.definitions.clone(), source })?;
    let table = Table::read(&definitions)?;
    let judgement = judgement::judge(&StoreFile::open(&arguments.old)?, &StoreFile::open(&arguments.new)?, &table)?;
    print!("{judgement}");
    println!("{}", if judgement.passes() { "The new store passes" } else { "The new store does not pass" });
    println!("This judges a store and not a data folder: it is not the whole judge");
    Ok(judgement.passes())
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
        for line in
            ["--old a --new b", "--old a --new b --definitions", "--old a --old a --new b --definitions c", "a b c"]
        {
            assert!(parsed(line).is_none(), "{line}");
        }
    }
}
