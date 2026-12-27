//! The report of a run: a folder of its own, which only its owner can read. It names records by their ids
//! and says how many there are of what. Beside the UUIDs of the projects and the names of components and
//! properties, it holds of what a record says each word under a property that fwd reads one of a fixed set from,
//! whatever string stands there, and what is in [`OLD_BUILD`] and in the copy of the new store.

mod run;
mod store_copy;
mod tables;
mod text;

use std::collections::BTreeMap;
use std::fmt::Display;
use std::fs::{self, DirBuilder, File};
use std::io::Write;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

pub use self::run::Run;
pub use self::store_copy::{StoreCopy, StoreCopyError};
pub use self::tables::ACCOUNTS_OF_THE_RECORDS;
use self::text::{checkouts, conversion, old_store};
use crate::carry::c8df01cc::survey::{FixedWords, Survey};
use crate::fwd::commons::table::TABLE;
use crate::fwd::commons::Minted;
use crate::fwd::former::checkouts::Checkouts;
use crate::fwd::Conversion;

/// What the report says to a person.
pub const TEXT: &str = "report.txt";
/// Everything that ended the run before it was done, one to a line. It is there only where something did.
pub const REFUSALS: &str = "refusals.txt";
/// The table of the Commons' definitions, for the judge.
pub const DEFINITIONS: &str = "definitions.tsv";
/// What the old build of fwd answered, which can hold what a record says where that build had something left to
/// carry over.
pub const OLD_BUILD: &str = "old-build.txt";
/// What of a run another on the same folder does not give again: the programs, the stores and the times.
pub const RUN: &str = "run.txt";

#[derive(Debug, thiserror::Error)]
#[error("writing the report, {path}: {error}")]
pub struct ReportError {
    path: PathBuf,
    error: std::io::Error,
}

/// It is there however the run ends, so that a person finds in it why one ended as it did.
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

    /// Says what becomes of the file of checkouts of each project, which `checkouts` gives by its path.
    pub fn of_the_checkouts(&mut self, checkouts: &BTreeMap<PathBuf, Checkouts>) -> Result<(), ReportError> {
        self.say(&checkouts::text(checkouts))
    }

    pub fn of_the_old_build(&self, told: &str) -> Result<(), ReportError> {
        self.write(OLD_BUILD, told)
    }

    /// Leaves the table that the judge is given.
    pub fn for_the_judge(&self) -> Result<(), ReportError> {
        self.write(DEFINITIONS, TABLE)
    }

    pub fn of_the_run(&self, run: &Run) -> Result<(), ReportError> {
        self.write(RUN, &run.to_string())
    }

    pub fn refused<T: Display>(&self, refusals: &[T]) -> Result<(), ReportError> {
        self.write(REFUSALS, &refusals.iter().map(|refusal| format!("{refusal}\n")).collect::<String>())
    }

    /// Where the file or folder `name` of the report is.
    pub fn path(&self, name: &str) -> PathBuf {
        self.folder.join(name)
    }

    /// Leaves a copy of the new store in the report, until it is dropped unless it is kept.
    pub fn copy_store(&self, store: &Path, sha256: &str) -> Result<StoreCopy, StoreCopyError> {
        StoreCopy::of(store, sha256, &self.folder)
    }

    pub fn into_text(self) -> String {
        self.text
    }

    fn say(&mut self, text: &str) -> Result<(), ReportError> {
        self.text.push_str(text);
        self.write(TEXT, &self.text)
    }

    /// Writes a file made new, `<name>.draft`, and gives it its name. What stood under that name, an earlier text or
    /// what somebody put there, loses it and is not written into: it could be a link to the former store.
    fn write(&self, name: &str, text: &str) -> Result<(), ReportError> {
        let (path, draft) = (self.path(name), self.path(&format!("{name}.draft")));
        let mut file = File::create_new(&draft).map_err(|error| ReportError { path: draft.clone(), error })?;
        file.write_all(text.as_bytes()).and_then(|()| fs::rename(&draft, &path)).map_err(|error| {
            // A run that fails can write the same file once more. Where the draft stays, that says so.
            let _ = fs::remove_file(&draft);
            ReportError { path, error }
        })
    }
}

#[cfg(test)]
mod tests;
