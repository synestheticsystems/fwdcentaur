//! The steps of a run, in their order. Each says what was met where it refuses, and leaves nothing behind
//! but the report.

use std::fs::{self, Permissions};
use std::path::Path;

use crate::carry::c8df01cc::store::OldStore;
use crate::carry::c8df01cc::survey::{Survey, SurveyError};
use crate::carry::new_store::{self, NewStoreError};
use crate::folder::{self, DataFolder, FolderError, TemporaryFolder, NEW_STORE};
use crate::fwd::commons::{Minted, OfTwoCommits};
use crate::fwd::former::known::known;
use crate::fwd::{Conversion, Refusals};
use crate::report::{Report, ReportError};
use crate::stop::Stop;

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
    #[error(transparent)]
    NewStore(#[from] NewStoreError),
}

/// Reads the data folder `from`, works out what its store becomes, and writes that to a report in the new
/// folder `report`. Gives what the report says to a person. Nothing is written into `from` or beside it.
pub fn survey(from: &Path, report: &Path) -> Result<String, RunError> {
    let minted = Minted::of_the_table()?;
    let folder = DataFolder::open(from)?;
    let mut report = Report::begin(folder.new_beside(report, &[])?)?;
    work_out(&folder.store(), &minted, &mut report)?;
    Ok(report.into_text())
}

/// Writes what the store at `from` becomes into a new one at `to`, where nothing is yet, with the report of
/// [`survey`] in the new folder `report`. Where it fails, or is asked to end, there is no store at `to`.
pub fn convert_store(from: &Path, to: &Path, report: &Path, stop: Stop) -> Result<String, RunError> {
    let minted = Minted::of_the_table()?;
    let staging = TemporaryFolder::beside(to, "partial")?;
    let mut report = Report::begin(report.to_owned())?;
    let conversion = work_out(from, &minted, &mut report)?;
    let permissions = fs::metadata(from).map_err(folder::io(from))?.permissions();
    make(&conversion, staging, permissions, to, stop)?;
    Ok(report.into_text())
}

/// Makes in `staging` the store that `conversion` tells of, and gives it its place at `to` once it was read
/// back.
fn make(
    conversion: &Conversion,
    staging: TemporaryFolder,
    permissions: Permissions,
    to: &Path,
    stop: Stop,
) -> Result<(), RunError> {
    let made = staging.path().join(NEW_STORE);
    new_store::write(&made, &conversion.contents(), stop)?;
    fs::set_permissions(&made, permissions).map_err(folder::io(&made))?;
    Ok(fs::rename(&made, to).map_err(folder::io(to))?)
}

/// Reads the store at `from` and works out what it becomes. The report says that, or everything the store is
/// refused for.
fn work_out(from: &Path, minted: &Minted, report: &mut Report) -> Result<Conversion, RunError> {
    let survey = match OldStore::open(from).map_err(SurveyError::from).and_then(|store| Survey::read(&store)) {
        Ok(survey) => survey,
        Err(error) => {
            match &error {
                SurveyError::Unsound(faults) => report.refused(&faults.0)?,
                SurveyError::Store(_) => report.refused(&[&error])?,
            }
            return Err(error.into());
        }
    };
    report.of_the_old_store(&survey, &known(minted).words)?;
    match Conversion::of(&survey, minted) {
        Ok(conversion) => {
            report.of_the_conversion(&survey, minted, &conversion)?;
            Ok(conversion)
        }
        Err(refusals) => {
            report.refused(&refusals.0)?;
            Err(RunError::Refused(refusals))
        }
    }
}

#[cfg(test)]
mod tests;
