//! The report of a run: a folder of its own, which only its owner can read. It names records by their ids
//! and says how many there are of what, and holds nothing of what a record says.

mod conversion;
mod old_store;
mod parted;
mod tables;

use std::fmt::Display;
use std::fs::{self, DirBuilder};
use std::os::unix::fs::DirBuilderExt;
use std::path::PathBuf;

pub use self::tables::ACCOUNTS_OF_THE_RECORDS;
use crate::carry::c8df01cc::survey::{FixedWords, Survey};
use crate::fwd::commons::table::TABLE;
use crate::fwd::commons::Minted;
use crate::fwd::Conversion;

/// What the report says to a person.
pub const TEXT: &str = "report.txt";
/// Everything that refused the store, one to a line. It is there only where something did.
pub const REFUSALS: &str = "refusals.txt";
/// The table of the Commons' definitions, for the judge.
pub const DEFINITIONS: &str = "definitions.tsv";

#[derive(Debug, thiserror::Error)]
#[error("writing the report, {path}: {error}")]
pub struct ReportError {
    path: PathBuf,
    error: std::io::Error,
}

#[derive(Debug)]
pub struct Report {
    folder: PathBuf,
    text: String,
}

impl Report {
    /// Makes `folder`, which is not there.
    pub fn begin(folder: PathBuf) -> Result<Self, ReportError> {
        DirBuilder::new().mode(0o700).create(&folder).map_err(|error| ReportError { path: folder.clone(), error })?;
        Ok(Self { folder, text: String::new() })
    }

    /// Says what `survey` holds, with the words under each of the properties `worded`.
    pub fn of_the_old_store(&mut self, survey: &Survey, worded: &[FixedWords]) -> Result<(), ReportError> {
        self.say(&old_store::text(survey, worded))
    }

    /// Says what the store becomes, with the tables that a judgment of the conversion makes too and that
    /// are held to it.
    pub fn of_the_conversion(
        &mut self,
        survey: &Survey,
        minted: &Minted,
        conversion: &Conversion,
    ) -> Result<(), ReportError> {
        for (name, table) in tables::of(survey, minted, conversion) {
            self.write(name, &table)?;
        }
        self.say(&conversion::text(survey, conversion))
    }

    pub fn for_the_judge(&self) -> Result<(), ReportError> {
        self.write(DEFINITIONS, TABLE)
    }

    /// Where the file or folder `name` of the report is.
    pub fn path(&self, name: &str) -> PathBuf {
        self.folder.join(name)
    }

    pub fn refused<T: Display>(&self, refusals: &[T]) -> Result<(), ReportError> {
        self.write(REFUSALS, &refusals.iter().map(|refusal| format!("{refusal}\n")).collect::<String>())
    }

    pub fn into_text(self) -> String {
        self.text
    }

    fn say(&mut self, text: &str) -> Result<(), ReportError> {
        self.text.push_str(text);
        self.write(TEXT, &self.text)
    }

    fn write(&self, name: &str, text: &str) -> Result<(), ReportError> {
        let path = self.path(name);
        fs::write(&path, text).map_err(|error| ReportError { path, error })
    }
}
