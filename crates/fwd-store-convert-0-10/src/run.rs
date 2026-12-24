//! The steps of a run, in their order. Each says what was met where it refuses, and leaves nothing behind
//! but the report.

use std::path::Path;

use crate::carry::c8df01cc::store::OldStore;
use crate::carry::c8df01cc::survey::{Survey, SurveyError};
use crate::folder::{DataFolder, FolderError};
use crate::fwd::commons::{Minted, OfTwoCommits};
use crate::fwd::former::known::known;
use crate::fwd::{Conversion, Refusals};
use crate::report::{Report, ReportError};

#[derive(Debug, thiserror::Error)]
pub enum RunError {
    #[error(transparent)]
    Table(#[from] OfTwoCommits),
    #[error(transparent)]
    Folder(#[from] FolderError),
    #[error(transparent)]
    Report(#[from] ReportError),
    #[error(transparent)]
    Store(#[from] SurveyError),
    #[error("the store holds what cannot be converted:\n{0}")]
    Refused(Refusals),
}

/// Reads the data folder `from`, works out what its store becomes, and writes that to a report in the new
/// folder `report`. Gives what the report says to a person. Nothing is written into `from` or beside it.
pub fn survey(from: &Path, report: &Path) -> Result<String, RunError> {
    let minted = Minted::of_the_table()?;
    let folder = DataFolder::open(from)?;
    let mut report = Report::begin(folder.new_beside(report, &[])?)?;
    let survey = match OldStore::open(&folder.store()).map_err(SurveyError::from).and_then(|store| Survey::read(&store))
    {
        Ok(survey) => survey,
        Err(error) => {
            match &error {
                SurveyError::Unsound(faults) => report.refused(&faults.0)?,
                SurveyError::Store(_) => report.refused(&[&error])?,
            }
            return Err(error.into());
        }
    };
    report.of_the_old_store(&survey, &known(&minted).words)?;
    match Conversion::of(&survey, &minted) {
        Ok(conversion) => {
            report.of_the_conversion(&survey, &minted, &conversion)?;
            Ok(report.into_text())
        }
        Err(refusals) => {
            report.refused(&refusals.0)?;
            Err(RunError::Refused(refusals))
        }
    }
}

#[cfg(test)]
mod tests;
