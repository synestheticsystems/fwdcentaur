//! The programs that a run is given and starts.

pub mod judge;
pub mod old_build;

use std::env;
use std::io;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{self, Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::files::{sha256_of, FileError};
use crate::stop::{Stop, Stopped};

/// A program, with the SHA-256 of its file by which a report names it.
#[derive(Debug)]
pub struct Program {
    pub path: PathBuf,
    pub sha256: String,
}

#[derive(Debug, thiserror::Error)]
pub enum ProgramError {
    #[error(transparent)]
    File(#[from] FileError),
    #[error("this program: {0}")]
    This(io::Error),
}

impl Program {
    /// The one at `path`, which is made absolute: a program can be started in another folder than this one.
    pub fn at(path: &Path) -> Result<Self, ProgramError> {
        let path = path::absolute(path).map_err(FileError::at(path))?;
        Ok(Self { sha256: sha256_of(&path)?, path })
    }

    /// The one that runs this.
    pub fn this() -> Result<Self, ProgramError> {
        Self::at(&env::current_exe().map_err(ProgramError::This)?)
    }

    pub fn command(&self) -> Command {
        Command::new(&self.path)
    }
}

/// How often a program that is waited for is looked at.
const EVERY: Duration = Duration::from_millis(20);

/// A program that was started. It is ended when this is dropped, with every process it has started.
#[derive(Debug)]
pub struct Running(Child);

impl Running {
    /// Starts `command` with nothing to read. It gets a group of its own, by which its processes are ended with
    /// it, and which a Ctrl-C at the terminal does not reach: whether it ends is for the run to say.
    pub fn start(mut command: Command) -> io::Result<Self> {
        command.stdin(Stdio::null()).process_group(0).spawn().map(Self)
    }

    pub fn id(&self) -> u32 {
        self.0.id()
    }

    /// Its status, if it has ended.
    pub fn ended(&mut self) -> io::Result<Option<ExitStatus>> {
        self.0.try_wait()
    }

    /// Waits until it has ended, or, where that comes first, until `limit` has passed since `began`, and gives
    /// none then.
    pub fn wait_within(&mut self, began: Instant, limit: Duration, stop: Stop) -> Result<Option<ExitStatus>, Waiting> {
        loop {
            if let Some(status) = self.ended()? {
                return Ok(Some(status));
            }
            if began.elapsed() >= limit {
                return Ok(None);
            }
            stop.look()?;
            thread::sleep(EVERY);
        }
    }

    /// Waits until it has ended.
    pub fn wait(&mut self, stop: Stop) -> Result<ExitStatus, Waiting> {
        let status = self.wait_within(Instant::now(), Duration::MAX, stop)?;
        Ok(status.expect("a limit that never passes"))
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Waiting {
    #[error(transparent)]
    Stopped(#[from] Stopped),
    #[error("waiting for a program: {0}")]
    Io(#[from] io::Error),
}

impl Drop for Running {
    fn drop(&mut self) {
        // The id of one that was waited for can be another's by now.
        if !matches!(self.0.try_wait(), Ok(None)) {
            return;
        }
        let id = libc::pid_t::try_from(self.0.id()).expect("the id that the system gave");
        // SAFETY: neither call has a precondition, and `waitid` writes into what it is given. The group is the
        // program's own: the id cannot be another's before the program is waited for, which this does not count as.
        unsafe {
            libc::kill(-id, libc::SIGKILL);
            // One that it was starting at that moment can have come through. It starts none once it is dead.
            let mut told = std::mem::zeroed();
            libc::waitid(libc::P_PID, id as libc::id_t, &mut told, libc::WEXITED | libc::WNOWAIT);
            libc::kill(-id, libc::SIGKILL);
        }
        // This ends, since nothing keeps a killed process, and what the program had open is closed then.
        let _ = self.0.wait();
    }
}

/// How a program ended, in words.
pub fn in_words(status: ExitStatus) -> String {
    match (status.code(), status.signal()) {
        (Some(code), _) => format!("status {code}"),
        (None, signal) => format!("signal {}", signal.unwrap_or_default()),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;

    fn shell(script: &str) -> Command {
        let mut shell = Command::new("/bin/sh");
        shell.args(["-c", script]);
        shell
    }

    #[test]
    fn a_program_that_is_not_waited_for_any_longer_is_ended_with_every_process_it_started() {
        let scratch = TempDir::new().unwrap();
        let [is_known, id] = ["known", "id"].map(|name| scratch.path().join(name));
        let script = format!("cd '{}'; sleep 600 & echo $! > id; : > known; wait", scratch.path().display());
        let mut program = Running::start(shell(&script)).unwrap();
        let stopped = program.wait(Stop::when(&|| is_known.exists()));
        assert!(matches!(stopped, Err(Waiting::Stopped(_))), "{stopped:?}");
        drop(program);
        let of_the_sleep = fs::read_to_string(id).unwrap().trim().parse().unwrap();
        // One that nobody waits for is there for a moment after its end.
        // SAFETY: signal 0 is not sent: `kill` says whether it could be.
        let gone = || unsafe { libc::kill(of_the_sleep, 0) } != 0;
        for _ in 0..500 {
            if gone() {
                return;
            }
            thread::sleep(EVERY);
        }
        panic!("it runs still");
    }

    #[test]
    fn a_program_is_waited_for_until_it_ends_or_the_limit_passes() {
        let status = Running::start(shell("exit 3")).unwrap().wait(Stop::NEVER).unwrap();
        assert_eq!(in_words(status), "status 3");
        let status = Running::start(shell("kill -KILL $$")).unwrap().wait(Stop::NEVER).unwrap();
        assert_eq!(in_words(status), "signal 9");
        let limit = Duration::from_millis(100);
        let mut program = Running::start(shell("sleep 600")).unwrap();
        assert!(program.wait_within(Instant::now(), limit, Stop::NEVER).unwrap().is_none());
    }
}
