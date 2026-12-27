//! The check that the old build of fwd has nothing left to carry over in a data folder. `fwd admin migrate` gives
//! older shapes of records the ones that build writes. No later build has it, so a record that still needed it
//! would stay as it is for good.
//!
//! The command writes where it changes something, and has no way to only look. So it never runs on the folder that
//! is converted: it runs on a copy of it, with a daemon of its own.

mod answer;
mod copy;

use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;
use std::thread;
use std::time::{Duration, Instant};

pub use self::answer::Unlike;
use self::copy::ServedCopy;
use crate::files::folder::{DataFolder, FolderError};
use crate::files::FileError;
use crate::programs::{in_words, Program, ProgramError, Running, Waiting};
use crate::stop::Stop;

#[derive(Debug, thiserror::Error)]
pub enum OldBuildError {
    #[error("{variable} would lead the old build of fwd to {path}, which is not in the copy made for it")]
    Elsewhere { variable: &'static str, path: PathBuf },
    #[error(
        "the old build's daemon ended with {} before it answered on the copy of the folder; what it printed is in the report",
        in_words(*.0)
    )]
    DaemonEnded(ExitStatus),
    #[error("the old build's daemon did not answer on the copy of the folder in {} seconds", .0.as_secs())]
    DaemonSilent(Duration),
    #[error("`fwd admin migrate` of the old build gave no answer for project {project} in {} seconds", .limit.as_secs())]
    NoAnswer { project: String, limit: Duration },
    #[error(
        "`fwd admin migrate` of the old build ended with {} for project {project}; what it said is in the report",
        in_words(*.status)
    )]
    Failed { project: String, status: ExitStatus },
    #[error("`fwd admin migrate` of the old build does not say that it changed nothing in project {project}: {unlike}. Its answer is in the report")]
    SomethingToMigrate { project: String, unlike: Unlike },
    #[error("the old build's daemon on the copy of the folder did not end in {} seconds after it was asked to", .0.as_secs())]
    DaemonStays(Duration),
    #[error(transparent)]
    Folder(#[from] FolderError),
    #[error(transparent)]
    File(#[from] FileError),
    #[error(transparent)]
    Program(#[from] ProgramError),
    #[error(transparent)]
    Waiting(#[from] Waiting),
}

/// How often it is looked whether the daemon answers.
const EVERY: Duration = Duration::from_millis(50);
/// How long `fwd daemon stop` is waited for once the daemon is gone: what it says changes nothing then.
const LAST_WORDS: Duration = Duration::from_secs(5);

/// The build of fwd that wrote the folder.
pub struct OldBuild {
    pub program: Program,
    /// How long one call of it can take: it can hang for good, and on a busy machine its daemon can need a minute
    /// before it answers.
    pub limit: Duration,
}

impl OldBuild {
    /// Runs `fwd admin migrate` for each of `projects` on a copy of `folder` beside `destination`, and refuses the
    /// folder unless every answer says that nothing was changed. Nothing is run a second time: a call that gave no
    /// answer may have changed something, and the next would not say so. What the old build answered is added to
    /// `told`, however this ends. Nothing else of the copy is left where this ends well.
    pub fn require_nothing_to_migrate(
        &self,
        folder: &DataFolder,
        projects: &[String],
        destination: &Path,
        told: &mut String,
        stop: Stop,
    ) -> Result<(), OldBuildError> {
        let copy = ServedCopy::of(folder, destination)?;
        // To copy a large folder takes a while.
        stop.look().map_err(Waiting::from)?;
        let done = self.ask_for_each(projects, &copy, told, stop);
        if done.is_err() {
            tell(told, "the daemon", &copy.printed("daemon")?);
            return done;
        }
        Ok(copy.remove()?)
    }

    fn ask_for_each(
        &self,
        projects: &[String],
        copy: &ServedCopy,
        told: &mut String,
        stop: Stop,
    ) -> Result<(), OldBuildError> {
        let daemon = self.serve(copy, told, stop)?;
        for project in projects {
            self.ask(project, copy, told, stop)?;
        }
        self.stop(daemon, copy, told, stop)
    }

    /// Starts the daemon and waits until it answers, so that no command has to: one gives up after ten seconds.
    fn serve(&self, copy: &ServedCopy, told: &mut String, stop: Stop) -> Result<Running, OldBuildError> {
        let began = Instant::now();
        let mut daemon = copy.serve(&self.program)?;
        while !copy.is_served_by(&daemon) {
            if let Some(status) = daemon.ended().map_err(Waiting::from)? {
                return Err(OldBuildError::DaemonEnded(status));
            }
            if began.elapsed() >= self.limit {
                return Err(OldBuildError::DaemonSilent(self.limit));
            }
            stop.look().map_err(Waiting::from)?;
            thread::sleep(EVERY);
        }
        say(told, format_args!("the daemon on the copy answered after {:.1} s", began.elapsed().as_secs_f64()));
        Ok(daemon)
    }

    fn ask(&self, project: &str, copy: &ServedCopy, told: &mut String, stop: Stop) -> Result<(), OldBuildError> {
        const CALL: &str = "migrate";
        // It is not to start another daemon where the one that was started here has ended.
        let arguments = ["--project", project, "--format", "json", "--no-autostart", "admin", "migrate"];
        let began = Instant::now();
        let mut call = copy.start(&self.program, arguments, CALL)?;
        let status = call.wait_within(began, self.limit, stop)?;
        drop(call);
        let printed = copy.printed(CALL)?;
        let ended = status.map_or("did not end".to_owned(), |status| format!("ended with {}", in_words(status)));
        let seconds = began.elapsed().as_secs_f64();
        say(told, format_args!("`fwd admin migrate` for project {project} {ended}, after {seconds:.1} s"));
        tell(told, "it", &printed);

        let project = project.to_owned();
        match status {
            None => Err(OldBuildError::NoAnswer { project, limit: self.limit }),
            Some(status) if !status.success() => Err(OldBuildError::Failed { project, status }),
            Some(_) => answer::require_nothing_changed(&printed[0])
                .map_err(|unlike| OldBuildError::SomethingToMigrate { project, unlike }),
        }
    }

    /// Asks the daemon to end and waits until its process is gone. `fwd daemon stop` gives up after ten seconds,
    /// so its answer does not tell.
    fn stop(&self, mut daemon: Running, copy: &ServedCopy, told: &mut String, stop: Stop) -> Result<(), OldBuildError> {
        const CALL: &str = "stop";
        let began = Instant::now();
        let mut call = copy.start(&self.program, ["daemon", "stop"], CALL)?;
        let Some(status) = daemon.wait_within(began, self.limit, stop)? else {
            tell(told, "`fwd daemon stop`", &copy.printed(CALL)?);
            return Err(OldBuildError::DaemonStays(self.limit));
        };
        let (seconds, ended) = (began.elapsed().as_secs_f64(), in_words(status));
        say(told, format_args!("the daemon was gone {seconds:.1} s after it was asked to end, with {ended}"));
        let status = call.wait_within(Instant::now(), LAST_WORDS, stop)?;
        drop(call);
        let ended = status.map_or("did not end".to_owned(), |status| format!("ended with {}", in_words(status)));
        say(told, format_args!("`fwd daemon stop` {ended}"));
        tell(told, "it", &copy.printed(CALL)?);
        Ok(())
    }
}

fn say(told: &mut String, line: std::fmt::Arguments) {
    writeln!(told, "{line}").expect("a string takes whatever is written to it");
}

/// Adds what `who` printed and what it said on the error stream, where it did.
fn tell(told: &mut String, who: &str, [printed, said]: &[Vec<u8>; 2]) {
    for (verb, text) in [("printed", printed), ("said", said)] {
        if !text.is_empty() {
            say(told, format_args!("{who} {verb}:\n{}", String::from_utf8_lossy(text).trim_end()));
        }
    }
}

#[cfg(test)]
mod tests;
