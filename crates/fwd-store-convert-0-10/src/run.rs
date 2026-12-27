//! The steps of a run, in their order. Each says what was met where it refuses, and a run that refuses leaves
//! nothing behind but its report.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::carry::c8df01cc::store::OldStore;
use crate::carry::c8df01cc::survey::{Survey, SurveyError};
use crate::carry::new_store::{self, NewStoreError};
use crate::files::folder::{DataFolder, FolderError, TemporaryFolder, NEW_STORE, OLD_STORE};
use crate::files::{sha256_of, FileError};
use crate::fwd::commons::{Minted, OfTwoCommits};
use crate::fwd::former::checkouts::{Checkouts, CheckoutsError};
use crate::fwd::former::known::known;
use crate::fwd::{Conversion, Refusals};
use crate::programs::judge::{self, JudgeError, Pair};
use crate::programs::old_build::{OldBuild, OldBuildError};
use crate::programs::{Program, ProgramError};
use crate::report::{Report, ReportError, Run, StoreCopyError};
use crate::stop::{Stop, Stopped};

#[derive(Debug, thiserror::Error)]
pub enum RunError {
    #[error(transparent)]
    Table(#[from] OfTwoCommits),
    #[error(transparent)]
    Folder(#[from] FolderError),
    #[error(transparent)]
    Program(#[from] ProgramError),
    #[error(transparent)]
    File(#[from] FileError),
    #[error(transparent)]
    Report(#[from] ReportError),
    #[error(transparent)]
    Store(#[from] SurveyError),
    #[error("the store holds what cannot be converted:\n{0}")]
    Refused(Refusals),
    #[error("{path}: {error}")]
    Checkouts { path: PathBuf, error: CheckoutsError },
    #[error(transparent)]
    OldBuild(#[from] OldBuildError),
    #[error(transparent)]
    NewStore(#[from] NewStoreError),
    #[error(transparent)]
    Judge(#[from] JudgeError),
    #[error(transparent)]
    StoreCopy(#[from] StoreCopyError),
    #[error(transparent)]
    Stopped(#[from] Stopped),
    #[error("{why}\nand the report does not say so: {error}")]
    Untold { why: Box<RunError>, error: ReportError },
}

impl RunError {
    /// Everything that was met, each by itself.
    fn each(&self) -> Vec<String> {
        match self {
            Self::Store(SurveyError::Unsound(faults)) => faults.0.iter().map(ToString::to_string).collect(),
            Self::Refused(refusals) => refusals.0.iter().map(ToString::to_string).collect(),
            Self::NewStore(NewStoreError::NotAsWritten(differences)) => {
                differences.0.iter().map(ToString::to_string).collect()
            }
            one => vec![one.to_string()],
        }
    }

    /// Has `report` say why its run ended.
    fn told_in(self, report: &Report) -> Self {
        match report.refused(&self.each()) {
            Ok(()) => self,
            Err(error) => Self::Untold { why: self.into(), error },
        }
    }
}

/// Reads the data folder `from`, works out what it becomes, and writes that to a report in the new folder
/// `report`. Gives what the report says to a person. Nothing is written into `from` or beside it.
pub fn survey(from: &Path, report: &Path) -> Result<String, RunError> {
    let minted = Minted::of_the_table()?;
    let folder = DataFolder::open(from)?;
    let mut report = Report::begin(folder.new_beside(report, &[])?)?;
    WorkedOut::of(&folder, &minted, &mut report, Stop::NEVER).map_err(|error| error.told_in(&report))?;
    Ok(report.into_text())
}

/// What a conversion is given.
#[derive(Debug, Clone)]
pub struct Given {
    /// The data folder, which is only read.
    pub from: PathBuf,
    /// The one to make.
    pub to: PathBuf,
    /// The build of fwd that wrote `from`.
    pub old_fwd: PathBuf,
    /// How long one call of it can take.
    pub old_fwd_limit: Duration,
    pub judge: PathBuf,
    /// The folder to make for the report.
    pub report: PathBuf,
}

/// Makes the data folder that `given.from` becomes, once the old build of fwd has nothing left to carry over in it
/// and the judge has passed what was made. Gives what the report says to a person. Where it fails, nothing is at
/// `given.to`. The last look at whether the run is asked to end is right before that folder gets its name. A run that
/// is asked to after that look ends well, with the folder there.
pub fn convert(given: &Given, stop: Stop) -> Result<String, RunError> {
    let mut run = Run::begin();
    let minted = Minted::of_the_table()?;
    let folder = DataFolder::open(&given.from)?;
    let to = folder.new_beside(&given.to, &[])?;
    let report = folder.new_beside(&given.report, &[&to])?;
    let [old_fwd, judge] = [Program::at(&given.old_fwd)?, Program::at(&given.judge)?];
    run.used(concat!(env!("CARGO_PKG_NAME"), " ", env!("CARGO_PKG_VERSION")), &Program::this()?.sha256);
    let limit = given.old_fwd_limit;
    run.used(format!("the old build of fwd, each call of which has {} seconds", limit.as_secs()), &old_fwd.sha256);
    run.used("the judge", &judge.sha256);

    let mut report = Report::begin(report)?;
    let work = Work { folder, to, old_build: OldBuild { program: old_fwd, limit }, judge };
    if let Err(error) = work.carry_out(&minted, &mut run, &mut report, stop) {
        let error = error.told_in(&report);
        return Err(match report.of_the_run(&run) {
            Ok(()) => error,
            Err(untold) => RunError::Untold { why: error.into(), error: untold },
        });
    }
    Ok(report.into_text())
}

/// A conversion of which it is settled that it can begin.
struct Work {
    folder: DataFolder,
    to: PathBuf,
    old_build: OldBuild,
    judge: Program,
}

impl Work {
    fn carry_out(&self, minted: &Minted, run: &mut Run, report: &mut Report, stop: Stop) -> Result<(), RunError> {
        let Self { folder, to, old_build, judge } = self;
        // First of all that is read here, so that whatever is written into the folder from now on is met at the end:
        // a command can register a project without a daemon, and the old build would not be asked for it.
        let before = folder.checksums()?;
        let projects = folder.projects()?;
        run.used(format!("{OLD_STORE}, the former store"), before.of_the_store());
        let WorkedOut { conversion, checkouts } = WorkedOut::of(folder, minted, report, stop)?;
        run.did("the former folder is read, and what it becomes is worked out");
        stop.look()?;

        let mut told = String::new();
        let nothing_left = old_build.require_nothing_to_migrate(folder, &projects, to, &mut told, stop);
        report.of_the_old_build(&told)?;
        nothing_left?;
        run.did("the old build of fwd has nothing left to carry over in a copy of it");

        let staging = TemporaryFolder::beside(to, "partial")?;
        let store = staging.path().join(NEW_STORE);
        new_store::write(&store, &conversion.contents(), stop)?;
        folder.give_store_permissions(&store)?;
        folder.carry_beside_the_store(staging.path(), &checkouts)?;
        let sha256 = sha256_of(&store)?;
        run.used(format!("{NEW_STORE}, the new store"), &sha256);
        run.did("the new store is written and read back, and the other files are beside it");

        let pair =
            Pair { old: folder.path(), old_store: before.of_the_store(), new: staging.path(), new_store: &sha256 };
        judge::require_passed(judge, &pair, report, stop)?;
        run.did("the judge passes the new folder");

        let copy = report.copy_store(&store, &sha256)?;
        folder.require_unchanged(&before)?;
        run.did("the new store is copied into the report, and the former folder is as it was");
        report.of_the_run(run)?;
        staging.become_the(to, folder.path(), stop)?;
        copy.keep();
        Ok(())
    }
}

/// What a data folder becomes.
struct WorkedOut {
    conversion: Conversion,
    /// The text of each project's checkouts, by the path of its file from the folder.
    checkouts: BTreeMap<PathBuf, String>,
}

impl WorkedOut {
    /// Reads `folder` and works out what it becomes, and has `report` say that.
    fn of(folder: &DataFolder, minted: &Minted, report: &mut Report, stop: Stop) -> Result<Self, RunError> {
        let survey = Survey::read(&OldStore::open(&folder.store()).map_err(SurveyError::from)?)?;
        report.of_the_old_store(&survey, &known(minted).words)?;
        stop.look()?;
        let conversion = Conversion::of(&survey, minted).map_err(RunError::Refused)?;
        let mut checkouts = BTreeMap::new();
        for (file, text) in folder.checkouts()? {
            let becomes = Checkouts::of(&text, &survey, &conversion.translation)
                .map_err(|error| RunError::Checkouts { path: folder.path().join(&file), error })?;
            checkouts.insert(file, becomes);
        }
        report.of_the_conversion(&survey, minted, &conversion)?;
        report.of_the_checkouts(&checkouts)?;
        let checkouts = checkouts.into_iter().map(|(file, becomes)| (file, becomes.text)).collect();
        Ok(Self { conversion, checkouts })
    }
}

#[cfg(test)]
mod tests;
