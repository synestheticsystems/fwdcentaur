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

/// A program that was started. It is ended when this is dropped, with every process of its group. Where it ends
/// before, those are ended once that is seen. A process that it started in a group of its own is not reached.
#[derive(Debug)]
pub struct Running {
    program: Child,
    /// Once it was waited for. Its id can be another's from then on, so no signal goes to it or to its group.
    status: Option<ExitStatus>,
}

impl Running {
    /// Starts `command` with nothing to read. It gets a group of its own, by which its processes are ended with
    /// it, and which a Ctrl-C at the terminal does not reach: whether it ends is for the run to say.
    pub fn start(mut command: Command) -> io::Result<Self> {
        // This process can have been started with SIGCHLD ignored, and then the system need not keep a program that
        // has ended until it was waited for: how it ended is lost, and its id can be another's at once.
        // SAFETY: the call has no precondition.
        unsafe { libc::signal(libc::SIGCHLD, libc::SIG_DFL) };
        command.stdin(Stdio::null()).process_group(0).spawn().map(|program| Self { program, status: None })
    }

    pub fn id(&self) -> u32 {
        self.program.id()
    }

    /// Its status, if it has ended. What it left running in its group is ended then.
    pub fn ended(&mut self) -> io::Result<Option<ExitStatus>> {
        if self.status.is_none() && self.is_over()? {
            self.kill_group();
            self.status = Some(self.program.wait()?);
        }
        Ok(self.status)
    }

    /// Whether it has ended, answered at once.
    fn is_over(&self) -> io::Result<bool> {
        // The call succeeds for a program that runs still too, and only the id tells the two apart.
        Ok(self.ended_id(libc::WNOHANG)? != 0)
    }

    /// Waits until it has ended.
    fn wait_until_over(&self) -> io::Result<()> {
        self.ended_id(0).map(drop)
    }

    /// Its id once it has ended. Until then this waits, or gives 0 where `option` is `WNOHANG`. The program stays
    /// to be waited for, so that its id stays its own.
    fn ended_id(&self, option: libc::c_int) -> io::Result<libc::pid_t> {
        // SAFETY: zeroes are a `siginfo_t`, and `waitid` has no precondition but one to write into.
        let (answer, ended) = unsafe {
            let mut told = std::mem::zeroed();
            let options = libc::WEXITED | libc::WNOWAIT | option;
            let answer = libc::waitid(libc::P_PID, self.program.id() as libc::id_t, &mut told, options);
            (answer, told.si_pid())
        };
        match answer {
            0 => Ok(ended),
            _ => Err(io::Error::last_os_error()),
        }
    }

    /// Kills what is in its group, which is its own only while it was not waited for.
    fn kill_group(&self) {
        debug_assert!(self.is_over().is_ok(), "it was waited for, and its id can be another's");
        let id = libc::pid_t::try_from(self.program.id()).expect("the id that the system gave");
        // It fails where nothing but the ended program is left in the group, and then there is nothing to end.
        // SAFETY: the call has no precondition.
        unsafe { libc::kill(-id, libc::SIGKILL) };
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
        // One that cannot be asked for is not known to have its id still.
        if !matches!(self.ended(), Ok(None)) {
            return;
        }
        self.kill_group();
        // One that it was starting at that moment can have come through. It starts none once it is dead. Where the
        // wait fails, the program is not known to have its id still.
        if self.wait_until_over().is_ok() {
            self.kill_group();
        }
        // Neither wait has a limit: a killed program that is in a call of the system which does not return is there
        // until it does. What the program had open is closed only then, and a folder that it works in is to stay so
        // long.
        let _ = self.program.wait();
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

    /// Of the process whose id is written at `id`.
    fn assert_is_gone(id: &Path) {
        let id = fs::read_to_string(id).unwrap().trim().parse().unwrap();
        // One that nobody waits for is there for a moment after its end.
        // SAFETY: signal 0 is not sent: `kill` says whether it could be.
        let gone = || unsafe { libc::kill(id, 0) } != 0;
        for _ in 0..500 {
            if gone() {
                return;
            }
            thread::sleep(EVERY);
        }
        panic!("it runs still");
    }

    #[test]
    fn a_program_that_is_not_waited_for_any_longer_is_ended_with_every_process_of_its_group() {
        let scratch = TempDir::new().unwrap();
        let [is_known, id] = ["known", "id"].map(|name| scratch.path().join(name));
        let script = format!("cd '{}'; sleep 600 & echo $! > id; : > known; wait", scratch.path().display());
        let mut program = Running::start(shell(&script)).unwrap();
        let stopped = program.wait(Stop::when(&|| is_known.exists()));
        assert!(matches!(stopped, Err(Waiting::Stopped(_))), "{stopped:?}");
        drop(program);
        assert_is_gone(&id);
    }

    #[test]
    fn what_a_program_left_running_is_ended_though_the_program_ended_first() {
        let scratch = TempDir::new().unwrap();
        let id = scratch.path().join("id");
        let left_running = || Running::start(shell(&format!("sleep 600 & echo $! > '{}'; exit 3", id.display())));

        let mut program = left_running().unwrap();
        let status = program.wait(Stop::NEVER).unwrap();
        assert_eq!(in_words(status), "status 3");
        assert_is_gone(&id);
        assert_eq!(program.ended().unwrap(), Some(status), "it is told again");

        let program = left_running().unwrap();
        program.wait_until_over().unwrap();
        assert!(program.is_over().unwrap());
        drop(program);
        assert_is_gone(&id);
    }

    /// Whether this is a process that runs the test `name` of this module and no other. Where it is not, one runs it
    /// here. What a process does with a signal holds for all its threads, so a test that changes that needs its own.
    fn is_alone_in_its_process(name: &str) -> bool {
        const ALONE: &str = "FWD_TEST_ALONE_IN_ITS_PROCESS";
        if env::var_os(ALONE).is_some() {
            return true;
        }
        let alone = Command::new(env::current_exe().unwrap())
            .args(["--exact", &format!("programs::tests::{name}"), "--nocapture"])
            .env(ALONE, "")
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&alone.stdout) + String::from_utf8_lossy(&alone.stderr);
        assert!(alone.status.success() && said.contains("1 passed"), "{said}");
        false
    }

    fn ignore_the_signal_that_tells_of_a_childs_end() {
        // SAFETY: the call has no precondition.
        unsafe { libc::signal(libc::SIGCHLD, libc::SIG_IGN) };
    }

    #[test]
    fn how_a_program_ended_is_known_though_the_signal_that_tells_of_it_was_ignored() {
        if !is_alone_in_its_process("how_a_program_ended_is_known_though_the_signal_that_tells_of_it_was_ignored") {
            return;
        }
        ignore_the_signal_that_tells_of_a_childs_end();
        let status = Running::start(shell("exit 3")).unwrap().wait(Stop::NEVER).unwrap();
        assert_eq!(in_words(status), "status 3");
    }

    /// The second signal would go to an id that is no longer known to be the program's, which `kill_group` asserts.
    #[cfg(debug_assertions)]
    #[test]
    fn a_program_that_the_system_does_not_keep_at_its_end_gets_no_second_signal() {
        if !is_alone_in_its_process("a_program_that_the_system_does_not_keep_at_its_end_gets_no_second_signal") {
            return;
        }
        let program = Running::start(shell("sleep 600")).unwrap();
        ignore_the_signal_that_tells_of_a_childs_end();
        drop(program);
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
